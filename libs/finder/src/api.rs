use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use ureq::Agent;
use ureq::http::{Method, Request};

use crate::broker::{
    Broker, BrokerError, Envelope, Event, Feed, File, Finding, Order, OrderId, Registered,
    ReservationId, Seq, Slot, SlotNumber, Verdict,
};
use crate::wire::{
    EndedIn, ErrorIn, EventsIn, FinderIn, FindingIn, NumbersIn, OrderReadIn, PageIn, PublishedIn,
    SlotIn,
};

const PAGE: u64 = 500;

#[derive(Clone, Debug)]
pub struct Config {
    pub base: String,
    pub token: String,
    pub finder: String,
    pub title: String,
    pub description: String,
}

pub struct Api {
    config: Config,
    agent: Agent,
}

enum Body {
    Empty,
    Json(Value),
    Bytes { media_type: String, bytes: Vec<u8> },
}

impl Api {
    pub fn new(config: Config) -> Self {
        // the log's long poll holds a request for 30 s
        let agent = Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent();

        Self { config, agent }
    }

    async fn call<T: DeserializeOwned + Send + 'static>(
        &self,
        method: Method,
        path: &str,
        body: Body,
    ) -> Result<T, BrokerError> {
        let agent = self.agent.clone();
        let url = format!("{}{path}", self.config.base);
        let call = format!("{method} {path}");
        let authorization = format!("Bearer {}", self.config.token);

        tokio::task::spawn_blocking(move || {
            let request =
                Request::builder().method(method).uri(&url).header("authorization", authorization);

            let sent = match body {
                Body::Empty => request.body(()).map(|request| agent.run(request)),
                Body::Json(value) => request
                    .header("content-type", "application/json")
                    .body(value.to_string())
                    .map(|request| agent.run(request)),
                Body::Bytes { media_type, bytes } => request
                    .header("content-type", media_type)
                    .body(bytes)
                    .map(|request| agent.run(request)),
            };

            let unreachable = |reason: String| BrokerError::Unreachable {
                reason: format!("{call}: {reason}"),
            };

            let mut response = sent
                .map_err(|error| unreachable(error.to_string()))?
                .map_err(|error| unreachable(error.to_string()))?;

            let status = response.status().as_u16();
            let text = response
                .body_mut()
                .read_to_string()
                .map_err(|error| unreachable(error.to_string()))?;

            if status >= 400 {
                let refusal = serde_json::from_str::<ErrorIn>(&text).unwrap_or(ErrorIn {
                    error: String::new(),
                    message: text,
                });

                return Err(BrokerError::Refused {
                    call,
                    status,
                    code: refusal.error,
                    message: refusal.message,
                });
            }

            serde_json::from_str(&text).map_err(|error| BrokerError::Unreadable {
                call,
                reason: error.to_string(),
            })
        })
        .await
        .map_err(|error| BrokerError::Unreachable {
            reason: error.to_string(),
        })?
    }
}

impl BrokerError {
    // a refusal about an order's state, named for the order it is about
    fn about(self, order: OrderId, slot: Option<SlotNumber>) -> Self {
        let BrokerError::Refused { code, .. } = &self else {
            return self;
        };

        match (code.as_str(), slot) {
            ("order_not_active", _) => BrokerError::NotActive { order },
            ("answer_final", _) => BrokerError::AnswerFinal { order },
            ("slot_ready" | "slot_released" | "slot_expired", Some(slot)) => {
                BrokerError::SlotClosed { order, slot }
            }
            _ => self,
        }
    }
}

#[async_trait]
impl Broker for Api {
    async fn register(&self) -> Result<Registered, BrokerError> {
        let body = json!({
            "title": self.config.title,
            "description": self.config.description,
        });

        let finder: FinderIn = self.call(Method::PUT, "/finders/me", Body::Json(body)).await?;

        Ok(Registered::new(finder.events_seq, finder.active_offers))
    }

    async fn order(&self, order: OrderId) -> Result<Option<Order>, BrokerError> {
        let path = format!("/orders/{order}");

        match self.call::<OrderReadIn>(Method::GET, &path, Body::Empty).await {
            Ok(read) => Ok(Some(Order::from(read.order))),
            Err(BrokerError::Refused { status: 404, .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn feed(&self, after: Seq) -> Result<Feed, BrokerError> {
        let path = format!(
            "/events?after={}&types=order.published,order.ended",
            after.value()
        );

        let read = match self.call::<EventsIn>(Method::GET, &path, Body::Empty).await {
            Ok(read) => read,
            Err(BrokerError::Refused { code, message, .. }) if code == "cursor_unknown" => {
                return Err(BrokerError::CursorUnknown { message });
            }
            Err(error) => return Err(error),
        };

        let mut events = Vec::new();

        for event in read.events {
            let unreadable = |error: serde_json::Error| BrokerError::Unreadable {
                call: format!("GET {path}"),
                reason: format!("an {} event: {error}", event.kind),
            };

            match event.kind.as_str() {
                "order.published" => {
                    let published: PublishedIn =
                        serde_json::from_str(event.data.get()).map_err(unreadable)?;

                    if published.audience.contains(&self.config.finder) {
                        events.push(Event::Published(Order::from(published.order)));
                    }
                }
                "order.ended" => {
                    let ended: EndedIn =
                        serde_json::from_str(event.data.get()).map_err(unreadable)?;

                    events.push(Event::Ended(ended.order_id));
                }
                other => {
                    tracing::warn!(
                        kind = other,
                        "the log answered an event it wasn't asked for"
                    );
                }
            }
        }

        Ok(Feed::new(read.next_after, events))
    }

    async fn answer(
        &self,
        order: OrderId,
        verdict: Verdict,
        reason: &str,
    ) -> Result<(), BrokerError> {
        let path = format!("/orders/{order}/answer");
        let body = json!({ "answer": verdict, "reason": reason });

        self.call::<Value>(Method::PUT, &path, Body::Json(body))
            .await
            .map_err(|error| error.about(order, None))?;

        Ok(())
    }

    async fn slots(&self, order: OrderId) -> Result<Vec<Slot>, BrokerError> {
        let mut slots = Vec::new();

        loop {
            let path = format!(
                "/orders/{order}/slots?holder={}&offset={}&limit={PAGE}",
                self.config.finder,
                slots.len()
            );

            let page: PageIn<SlotIn> = self.call(Method::GET, &path, Body::Empty).await?;
            let read = page.items.len();
            slots.extend(page.items.into_iter().map(Slot::from));

            if read == 0 || slots.len() as u64 >= page.total {
                return Ok(slots);
            }
        }
    }

    async fn reserve(
        &self,
        order: OrderId,
        reservation: ReservationId,
    ) -> Result<SlotNumber, BrokerError> {
        let path = format!("/orders/{order}/slots");
        let body = json!({ "id": reservation, "count": 1 });

        let reserved: NumbersIn = self
            .call(Method::POST, &path, Body::Json(body))
            .await
            .map_err(|error| error.about(order, None))?;

        reserved.numbers.first().copied().ok_or_else(|| BrokerError::Unreadable {
            call: format!("POST {path}"),
            reason: format!("the reservation {reservation} answered no slot"),
        })
    }

    async fn upload(
        &self,
        order: OrderId,
        slot: SlotNumber,
        file: &File,
    ) -> Result<(), BrokerError> {
        let path = format!("/orders/{order}/slots/{slot}/files/{}", file.name());
        let body = Body::Bytes {
            media_type: file.media_type().to_owned(),
            bytes: file.bytes().to_vec(),
        };

        self.call::<Value>(Method::PUT, &path, body)
            .await
            .map_err(|error| error.about(order, Some(slot)))?;

        Ok(())
    }

    async fn ready(
        &self,
        order: OrderId,
        slot: SlotNumber,
        envelope: &Envelope,
    ) -> Result<(), BrokerError> {
        let path = format!("/orders/{order}/slots/{slot}/ready");
        let observed_at =
            envelope.observed_at().format(&Rfc3339).map_err(|error| BrokerError::Unreadable {
                call: format!("POST {path}"),
                reason: format!("the envelope's time: {error}"),
            })?;

        let body = json!({
            "observed_at": observed_at,
            "title": envelope.title(),
            "url": envelope.url(),
            "ref": envelope.reference(),
            "roles": envelope.roles(),
        });

        self.call::<Value>(Method::POST, &path, Body::Json(body))
            .await
            .map_err(|error| error.about(order, Some(slot)))?;

        Ok(())
    }

    async fn release(&self, order: OrderId, slot: SlotNumber) -> Result<(), BrokerError> {
        let path = format!("/orders/{order}/slots/{slot}/release");

        self.call::<Value>(Method::POST, &path, Body::Empty)
            .await
            .map_err(|error| error.about(order, Some(slot)))?;

        Ok(())
    }

    // findings list in the order they became ready, so the newest are read from the end, back to `since`
    async fn findings_since(&self, since: OffsetDateTime) -> Result<Vec<Finding>, BrokerError> {
        let finder = &self.config.finder;
        let counted: PageIn<FindingIn> = self
            .call(
                Method::GET,
                &format!("/findings?finder={finder}&offset=0&limit=1"),
                Body::Empty,
            )
            .await?;

        let mut findings = Vec::new();
        let mut end = counted.total;

        while end > 0 {
            let offset = end.saturating_sub(PAGE);
            let path = format!(
                "/findings?finder={finder}&offset={offset}&limit={}",
                end - offset
            );

            let page: PageIn<FindingIn> = self.call(Method::GET, &path, Body::Empty).await?;
            let older = page.items.first().is_none_or(|finding| finding.closed_at < since);

            findings.extend(
                page.items
                    .into_iter()
                    .filter(|finding| finding.closed_at >= since)
                    .map(Finding::from),
            );

            if older {
                break;
            }

            end = offset;
        }

        Ok(findings)
    }
}
