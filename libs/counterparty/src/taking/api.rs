use std::collections::BTreeMap;
use std::error::Error;
use std::iter;
use std::time::Duration;

use async_trait::async_trait;
use counterparty_domain::fingerprint::Fingerprint;
use reqwest::{Client, Method};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::taking::broker::{
    Broker, BrokerError, Envelope, Event, Feed, File, Finding, Order, OrderId, Registered,
    Repeated, ReservationId, Seq, Serving, Slot, SlotNumber, Verdict,
};
use crate::taking::wire::{
    CounterpartyIn, EndedIn, ErrorIn, EventsIn, FindingIn, KnownFilesIn, NumbersIn, OrderReadIn,
    PageIn, PublishedIn, RepeatedIn, ServingIn, SlotIn,
};

const PAGE: u64 = 500;

#[derive(Clone, Debug)]
pub struct Config {
    pub base: String,
    pub token: String,
    pub counterparty: String,
    pub title: String,
    pub description: String,
}

pub struct Api {
    config: Config,
    http: Client,
}

enum Body {
    Empty,
    Json(Value),
    Bytes { media_type: String, bytes: Vec<u8> },
}

impl Api {
    pub fn new(config: Config) -> Result<Self, BrokerError> {
        // the log's long poll holds a request for 30 s
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|error| BrokerError::Unreachable {
                reason: format!("its client can't be built: {error}"),
            })?;

        Ok(Self { config, http })
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Body,
    ) -> Result<T, BrokerError> {
        let call = format!("{method} {path}");
        let unreachable = |error: reqwest::Error| {
            let error = error.without_url();
            let causes = iter::successors(Some(&error as &(dyn Error + 'static)), |cause| {
                (*cause).source()
            })
            .map(|cause| cause.to_string())
            .collect::<Vec<_>>();

            BrokerError::Unreachable {
                reason: format!("{call}: {}", causes.join(": ")),
            }
        };

        let request = self
            .http
            .request(method, format!("{}{path}", self.config.base))
            .bearer_auth(&self.config.token);
        let request = match body {
            Body::Empty => request,
            Body::Json(value) => request.json(&value),
            Body::Bytes { media_type, bytes } => {
                request.header("content-type", media_type).body(bytes)
            }
        };

        let response = request.send().await.map_err(unreachable)?;
        let status = response.status().as_u16();
        let text = response.text().await.map_err(unreachable)?;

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
    fn counterparty(&self) -> &str {
        &self.config.counterparty
    }

    async fn register(&self) -> Result<Registered, BrokerError> {
        let body = json!({
            "title": self.config.title,
            "description": self.config.description,
        });

        let counterparty: CounterpartyIn =
            self.call(Method::PUT, "/counterparties/me", Body::Json(body)).await?;

        Ok(Registered::new(
            counterparty.events_seq,
            counterparty.active_offers,
        ))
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

                    if published.audience.contains(&self.config.counterparty) {
                        events.push(Event::Published(published.order.id));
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

    async fn looked(&self, order: OrderId, missed: Option<&str>) -> Result<(), BrokerError> {
        let path = format!("/orders/{order}/looked");
        let body = json!({ "missed": missed });

        self.call::<Value>(Method::POST, &path, Body::Json(body))
            .await
            .map_err(|error| error.about(order, None))?;

        Ok(())
    }

    async fn slots(&self, order: OrderId) -> Result<Vec<Slot>, BrokerError> {
        let mut slots = Vec::new();

        loop {
            let path = format!(
                "/orders/{order}/slots?holder={}&offset={}&limit={PAGE}",
                self.config.counterparty,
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
            "fingerprint": envelope.fingerprint().map(Fingerprint::as_str),
            "fingerprints": envelope
                .fingerprints()
                .iter()
                .map(|(file, fingerprint)| (file.as_str(), fingerprint.as_str()))
                .collect::<BTreeMap<_, _>>(),
        });

        self.call::<Value>(Method::POST, &path, Body::Json(body))
            .await
            .map_err(|error| error.about(order, Some(slot)))?;

        Ok(())
    }

    async fn known(
        &self,
        files: &[Fingerprint],
    ) -> Result<BTreeMap<Fingerprint, String>, BrokerError> {
        let asked = files.iter().map(Fingerprint::as_str).collect::<Vec<_>>();
        let body = json!({ "fingerprints": asked });

        let read: KnownFilesIn = self.call(Method::POST, "/files/known", Body::Json(body)).await?;

        let known = files.iter().filter_map(|asked| {
            let file = read.known.iter().find(|file| file.fingerprint == asked.as_str())?;

            Some((asked.clone(), file.media_type.clone()))
        });

        Ok(known.collect())
    }

    async fn repeat(
        &self,
        order: OrderId,
        reservation: ReservationId,
        fingerprint: &Fingerprint,
        observed_at: OffsetDateTime,
    ) -> Result<Repeated, BrokerError> {
        let path = format!("/orders/{order}/findings");
        let observed_at =
            observed_at.format(&Rfc3339).map_err(|error| BrokerError::Unreadable {
                call: format!("POST {path}"),
                reason: format!("the time it was seen: {error}"),
            })?;
        let body = json!({
            "id": reservation,
            "fingerprint": fingerprint.as_str(),
            "observed_at": observed_at,
        });

        let error = match self.call::<RepeatedIn>(Method::POST, &path, Body::Json(body)).await {
            Ok(repeated) => return Ok(Repeated::Posted(repeated.slot.n)),
            Err(error) => error,
        };
        let code = match &error {
            BrokerError::Refused { code, .. } => code.as_str(),
            BrokerError::Unreachable { .. }
            | BrokerError::Unreadable { .. }
            | BrokerError::CursorUnknown { .. }
            | BrokerError::NotActive { .. }
            | BrokerError::SlotClosed { .. }
            | BrokerError::AnswerFinal { .. } => return Err(error),
        };

        match code {
            "fingerprint_unknown" => Ok(Repeated::Unknown),
            "slot_ready" | "slot_released" | "slot_expired" => Ok(Repeated::Closed),
            _ => Err(error.about(order, None)),
        }
    }

    async fn findings_since(&self, since: OffsetDateTime) -> Result<Vec<Finding>, BrokerError> {
        let counterparty = &self.config.counterparty;
        let counted: PageIn<FindingIn> = self
            .call(
                Method::GET,
                &format!("/findings?counterparty={counterparty}&offset=0&limit=1"),
                Body::Empty,
            )
            .await?;

        let mut findings = Vec::new();
        let mut end = counted.total;

        while end > 0 {
            let offset = end.saturating_sub(PAGE);
            let path = format!(
                "/findings?counterparty={counterparty}&offset={offset}&limit={}",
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

    async fn serving(&self) -> Result<Vec<Serving>, BrokerError> {
        let mut placed = Vec::<ServingIn>::new();

        loop {
            let path = format!(
                "/orders?owner={}&state=active&offset={}&limit={PAGE}",
                self.config.counterparty,
                placed.len()
            );

            let page: PageIn<ServingIn> = self.call(Method::GET, &path, Body::Empty).await?;
            let read = page.items.len();
            placed.extend(page.items);

            if read == 0 || placed.len() as u64 >= page.total {
                break;
            }
        }

        Ok(placed
            .into_iter()
            .filter_map(|order| order.serves.map(|serves| Serving::new(order.id, serves)))
            .collect())
    }

    async fn cancel(&self, order: OrderId) -> Result<(), BrokerError> {
        let path = format!("/orders/{order}/cancel");

        let cancelled = self
            .call::<Value>(Method::POST, &path, Body::Empty)
            .await
            .map_err(|error| error.about(order, None));

        match cancelled {
            Ok(_) | Err(BrokerError::NotActive { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }
}
