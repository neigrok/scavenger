use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{StreamExt, TryStreamExt};
use reqwest::header::CONTENT_TYPE;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;

use crate::placing::counterparties::{Counterparty, CounterpartyState};
use crate::placing::findings::{FileDownload, Finding, FindingFilter};
use crate::placing::ids::{FileName, LogId, OrderId, ScheduleId, Seq};
use crate::placing::log::{Cursor, EventPage};
use crate::placing::orders::{NewOrder, Order, OrderFilter, OrderRead, OrderState, Thread};
use crate::placing::port::{AsOf, Broker, BrokerError, Connection, Listed, Window};
use crate::placing::schedules::{Schedule, ScheduleFilter, ScheduleTerms};
use crate::placing::slots::Slot;
use crate::placing::wire::{
    CounterpartyIn, EventPageIn, ListedIn, NewOrderOut, OrderIn, OrderReadIn, RefusalIn, RunOut,
    ScheduleAsOfIn, ScheduleIn, ScheduleTermsOut, SlotAsOfIn, SlotIn, ThreadAsOfIn, ThreadIn,
};

pub struct Token(String);

impl Token {
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    pub fn secret(&self) -> &str {
        &self.0
    }
}

pub struct HttpBroker {
    connection: Connection,
    token: Token,
    http: reqwest::Client,
}

impl HttpBroker {
    pub fn new(connection: Connection, token: Token) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(Duration::from_secs(60))
            .build()?;

        Ok(Self {
            connection,
            token,
            http,
        })
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let mut url = self.connection.broker().clone();
        url.set_path(path);

        self.http.request(method, url).bearer_auth(self.token.secret())
    }

    async fn answer(&self, path: &str, request: RequestBuilder) -> Result<Response, BrokerError> {
        let response = request.send().await.map_err(|error| BrokerError::Unreachable {
            broker: self.connection.broker().clone(),
            reason: reason(error),
        })?;

        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(BrokerError::TokenRefused {
                client: self.connection.client().clone(),
            });
        }

        let refusal: RefusalIn =
            response.json().await.map_err(|error| BrokerError::Unreadable {
                path: path.to_string(),
                status,
                reason: reason(error),
            })?;
        if refusal.error == "cursor_unknown"
            && let (Some(last_seq), Some(log_id)) = (refusal.last_seq, refusal.log_id)
        {
            return Err(BrokerError::CursorUnknown {
                last_seq: Seq::new(last_seq),
                log_id: LogId::new(log_id),
            });
        }

        Err(BrokerError::Refused {
            status,
            code: refusal.error,
            message: refusal.message,
        })
    }

    async fn read<In, T>(&self, path: &str, request: RequestBuilder) -> Result<T, BrokerError>
    where
        In: DeserializeOwned,
        T: TryFrom<In>,
        T::Error: ToString,
    {
        let response = self.answer(path, request).await?;

        let status = response.status();
        let unreadable = |reason| BrokerError::Unreadable {
            path: path.to_string(),
            status,
            reason,
        };
        let read: In = response.json().await.map_err(|error| unreadable(reason(error)))?;
        T::try_from(read).map_err(|error| unreadable(error.to_string()))
    }
}

fn reason(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut reason = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        reason.push_str(": ");
        reason.push_str(&cause.to_string());
        source = cause.source();
    }

    reason
}

#[async_trait]
impl Broker for HttpBroker {
    fn connection(&self) -> &Connection {
        &self.connection
    }

    async fn log_end(&self) -> Result<Cursor, BrokerError> {
        let path = "/events";
        let request = self
            .request(Method::GET, path)
            .query(&[("after", u64::MAX)])
            .timeout(Duration::from_secs(10));

        match self.answer(path, request).await {
            Err(BrokerError::CursorUnknown { last_seq, log_id }) => {
                Ok(Cursor::new(last_seq, log_id))
            }
            Err(error) => Err(error),
            Ok(response) => Err(BrokerError::Unreadable {
                path: path.to_string(),
                status: response.status(),
                reason: format!(
                    "a read after {} was answered as if the log went on",
                    u64::MAX
                ),
            }),
        }
    }

    async fn events(&self, cursor: &Cursor, limit: usize) -> Result<EventPage, BrokerError> {
        let path = "/events";
        let request = self
            .request(Method::GET, path)
            .query(&[("after", cursor.after().value())])
            .query(&[("log_id", cursor.log_id().as_str())])
            .query(&[("limit", limit)])
            .timeout(Duration::from_secs(45));

        self.read::<EventPageIn, _>(path, request).await
    }

    async fn counterparties(
        &self,
        state: Option<CounterpartyState>,
        window: Window,
    ) -> Result<Listed<Counterparty>, BrokerError> {
        let path = "/counterparties";
        let state: Vec<_> = state.map(|state| ("state", state.name())).into_iter().collect();
        let request = self
            .request(Method::GET, path)
            .query(&state)
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        self.read::<ListedIn<CounterpartyIn>, _>(path, request).await
    }

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError> {
        let path = "/findings";
        let request = self
            .request(Method::GET, path)
            .query(&filter.pairs())
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        self.read::<ListedIn<SlotIn>, _>(path, request).await
    }

    async fn orders(
        &self,
        filter: &OrderFilter,
        window: Window,
    ) -> Result<Listed<Order>, BrokerError> {
        let path = "/orders";
        let request = self
            .request(Method::GET, path)
            .query(&filter.pairs())
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        self.read::<ListedIn<OrderIn>, _>(path, request).await
    }

    async fn order(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let path = format!("/orders/{}", order.uuid());
        let request = self.request(Method::GET, &path).timeout(Duration::from_secs(10));

        self.read::<OrderReadIn, _>(&path, request).await
    }

    async fn threads(
        &self,
        state: Option<OrderState>,
        window: Window,
    ) -> Result<Listed<Thread>, BrokerError> {
        let path = "/threads";
        let mut request = self
            .request(Method::GET, path)
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        if let Some(state) = state {
            request = request.query(&[("state", state.name())]);
        }

        self.read::<ListedIn<ThreadIn>, _>(path, request).await
    }

    async fn thread(&self, order: OrderId) -> Result<AsOf<Thread>, BrokerError> {
        let path = format!("/orders/{}/thread", order.uuid());
        let request = self.request(Method::GET, &path).timeout(Duration::from_secs(10));

        self.read::<ThreadAsOfIn, _>(&path, request).await
    }

    async fn slots(&self, order: OrderId, window: Window) -> Result<Listed<Slot>, BrokerError> {
        let path = format!("/orders/{}/slots", order.uuid());
        let request = self
            .request(Method::GET, &path)
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        self.read::<ListedIn<SlotIn>, _>(&path, request).await
    }

    async fn slot(&self, order: OrderId, n: u64) -> Result<AsOf<Slot>, BrokerError> {
        let path = format!("/orders/{}/slots/{n}", order.uuid());
        let request = self.request(Method::GET, &path).timeout(Duration::from_secs(10));

        self.read::<SlotAsOfIn, _>(&path, request).await
    }

    async fn schedules(
        &self,
        filter: &ScheduleFilter,
        window: Window,
    ) -> Result<Listed<Schedule>, BrokerError> {
        let path = "/schedules";
        let request = self
            .request(Method::GET, path)
            .query(&filter.pairs())
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        self.read::<ListedIn<ScheduleIn>, _>(path, request).await
    }

    async fn schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let path = format!("/schedules/{}", schedule.uuid());
        let request = self.request(Method::GET, &path).timeout(Duration::from_secs(10));

        self.read::<ScheduleAsOfIn, _>(&path, request).await
    }

    async fn save_schedule(
        &self,
        schedule: ScheduleId,
        terms: &ScheduleTerms,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        let path = format!("/schedules/{}", schedule.uuid());
        let request = self
            .request(Method::PUT, &path)
            .json(&ScheduleTermsOut::from(terms))
            .timeout(Duration::from_secs(10));

        self.read::<ScheduleAsOfIn, _>(&path, request).await
    }

    async fn pause_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let path = format!("/schedules/{}/pause", schedule.uuid());
        let request = self.request(Method::POST, &path).timeout(Duration::from_secs(10));

        self.read::<ScheduleAsOfIn, _>(&path, request).await
    }

    async fn resume_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let path = format!("/schedules/{}/resume", schedule.uuid());
        let request = self.request(Method::POST, &path).timeout(Duration::from_secs(10));

        self.read::<ScheduleAsOfIn, _>(&path, request).await
    }

    async fn run_schedule(
        &self,
        schedule: ScheduleId,
        order: OrderId,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        let path = format!("/schedules/{}/run", schedule.uuid());
        let request = self
            .request(Method::POST, &path)
            .json(&RunOut::from(order))
            .timeout(Duration::from_secs(10));

        self.read::<ScheduleAsOfIn, _>(&path, request).await
    }

    async fn end_schedule(&self, schedule: ScheduleId) -> Result<(), BrokerError> {
        let path = format!("/schedules/{}", schedule.uuid());
        let request = self.request(Method::DELETE, &path).timeout(Duration::from_secs(10));

        self.answer(&path, request).await?;
        Ok(())
    }

    async fn publish(&self, order: &NewOrder) -> Result<OrderRead, BrokerError> {
        let path = "/orders";
        let request = self
            .request(Method::POST, path)
            .json(&NewOrderOut::from(order))
            .timeout(Duration::from_secs(10));

        self.read::<OrderReadIn, _>(path, request).await
    }

    async fn cancel(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let path = format!("/orders/{}/cancel", order.uuid());
        let request = self.request(Method::POST, &path).timeout(Duration::from_secs(10));

        self.read::<OrderReadIn, _>(&path, request).await
    }

    async fn file(
        &self,
        order: OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError> {
        let path = format!("/orders/{}/slots/{n}/files/{}", order.uuid(), name.path());
        let response = self.answer(&path, self.request(Method::GET, &path)).await?;

        let status = response.status();
        let Some(media_type) = response.headers().get(CONTENT_TYPE).cloned() else {
            return Err(BrokerError::Unreadable {
                path,
                status,
                reason: "it has no Content-Type".to_string(),
            });
        };
        let size = response.content_length();

        let broker = self.connection.broker().clone();
        let bytes = response
            .bytes_stream()
            .map_err(move |error| BrokerError::Unreachable {
                broker: broker.clone(),
                reason: reason(error),
            })
            .boxed();

        Ok(FileDownload::new(media_type, size, bytes))
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::extract::{Path, RawQuery};
    use axum::http::HeaderMap;
    use axum::http::header::AUTHORIZATION;
    use axum::response::IntoResponse;
    use axum::routing::{get, post, put};
    use reqwest::Url;
    use serde_json::{Value, json};
    use tokio::net::TcpListener;
    use uuid::uuid;

    use super::*;
    use crate::placing::ids::{ClientId, ScheduleId, Seq};
    use crate::placing::orders::{Answer, Answered, Content, NewOrder, OrderEnd};

    async fn findings(
        headers: HeaderMap,
        RawQuery(query): RawQuery,
    ) -> (StatusCode, axum::Json<Value>) {
        if headers.get(AUTHORIZATION).is_none_or(|value| value != "Bearer big-secret") {
            let refusal = json!({"error": "unauthorized", "message": "unknown token"});
            return (StatusCode::UNAUTHORIZED, axum::Json(refusal));
        }
        if query.as_deref() == Some("series=44444444-4444-4444-4444-444444444444&offset=0&limit=1")
        {
            let refusal = json!({"error": "not_found", "message": "no schedule 44444444"});
            return (StatusCode::NOT_FOUND, axum::Json(refusal));
        }

        let finding = json!({
            "order_id": "11111111-1111-1111-1111-111111111111",
            "n": 1,
            "holder": "jane",
            "reservation": "22222222-2222-2222-2222-222222222222",
            "state": "ready",
            "files": [{"name": "photos/1.jpg", "media_type": "image/jpeg", "size": 100, "sha256": "00", "role": null}],
            "reserved_at": "2026-01-01T10:00:00.000Z",
            "closed_at": "2026-01-01T10:00:05.000Z",
            "envelope": {"observed_at": "2026-01-01T09:00:00.000Z", "title": query, "url": null, "ref": "bike-1"},
            "posted_seq": 7,
        });
        let page =
            json!({"items": [finding], "offset": 0, "limit": 1, "total": 30, "events_seq": 42});
        (StatusCode::OK, axum::Json(page))
    }

    async fn file(Path((order, n, name)): Path<(String, u64, String)>) -> axum::response::Response {
        if name == "crash.png" {
            return (StatusCode::INTERNAL_SERVER_ERROR, "").into_response();
        }

        (
            [("content-type", "image/png")],
            format!("{order} {n} {name}"),
        )
            .into_response()
    }

    async fn broker_at(url: Url, secret: &str) -> HttpBroker {
        let connection = Connection::new(url, ClientId::new("john".to_string()));

        HttpBroker::new(connection, Token::new(secret.to_string())).unwrap()
    }

    async fn events(RawQuery(query): RawQuery) -> (StatusCode, axum::Json<Value>) {
        let query = query.unwrap_or_default();
        if query == format!("after={}", u64::MAX) {
            let refusal = json!({
                "error": "cursor_unknown",
                "message": "the cursor is beyond the end of the log",
                "last_seq": 40,
                "log_id": "big-log",
            });
            return (StatusCode::CONFLICT, axum::Json(refusal));
        }

        let finding_without_envelope = json!({
            "order_id": "11111111-1111-1111-1111-111111111111",
            "n": 1,
            "counterparty": "jane",
            "series": null,
            "files": [],
        });
        let events = json!([
            {"seq": 41, "at": "2026-01-01T10:00:00.000Z", "type": "finding.posted", "data": finding_without_envelope},
            {"seq": 42, "at": "2026-01-01T10:00:01.000Z", "type": query, "data": {}},
        ]);
        let page = json!({"events": events, "next_after": 42, "log_id": "big-log"});
        (StatusCode::OK, axum::Json(page))
    }

    async fn order(Path(order): Path<String>) -> axum::response::Response {
        let (state, ended_at) = match order.as_str() {
            "11111111-1111-1111-1111-111111111111" => ("cancelled", "\"2026-01-01T11:00:00.000Z\""),
            _ => ("active", "\"2026-01-01T11:00:00.000Z\""),
        };
        let body = format!(
            r#"{{"order": {{"id": "{order}", "owner": "john", "published_at": "2026-01-01T10:00:00.000Z",
                "active_until": "2026-01-01T12:00:00.000Z", "content": {{"want": "Red bicycle",  "max_price":1.50e3}},
                "series": null, "state": "{state}", "ended_at": {ended_at}}},
            "offers": [{{"order_id": "{order}", "counterparty": "joe", "answer": "no", "reason": "Only sells cars",
                "offered_at": "2026-01-01T10:00:00.000Z", "answered_at": "2026-01-01T10:02:00.000Z",
                "findings": 0, "slots_open": 0}}],
            "summary": {{"answers": {{"yes": 0, "no": 1, "none": 0}}, "findings": 0, "slots_open": 0}},
            "events_seq": 42}}"#
        );

        ([(CONTENT_TYPE, "application/json")], body).into_response()
    }

    async fn refused_write(method: Method, body: String) -> (StatusCode, axum::Json<Value>) {
        let refusal = json!({"error": "invalid", "message": format!("{method} {body}")});
        (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(refusal))
    }

    async fn counterparties(RawQuery(query): RawQuery) -> axum::Json<Value> {
        let shop = json!({
            "id": "big-shop",
            "title": query,
            "description": "Lamps and kettles",
            "registered_at": "2026-01-01T09:00:00.000Z",
            "state": "registered",
        });
        let market = json!({
            "id": "flea-market",
            "title": "Flea market",
            "description": null,
            "registered_at": "2026-01-01T08:00:00.000Z",
            "state": "unregistered",
        });

        axum::Json(
            json!({"items": [shop, market], "offset": 0, "limit": 2, "total": 2, "events_seq": 42}),
        )
    }

    async fn run(Path(schedule): Path<String>, body: String) -> axum::Json<Value> {
        let asked: Value = serde_json::from_str(&body).unwrap();
        let schedule = json!({
            "id": schedule,
            "owner": "john",
            "template": {"want": "Green lamp"},
            "cron": "0 9 * * mon",
            "active_for": "P7D",
            "state": "running",
            "current_order": asked["order"],
            "next_fire_at": "2026-01-05T09:00:00.000Z",
            "last_error": body,
        });

        axum::Json(json!({"schedule": schedule, "events_seq": 43}))
    }

    async fn threads(RawQuery(query): RawQuery) -> axum::Json<Value> {
        let order = |id: &str, owner: &str, serves: Value, want: Value| {
            json!({
                "id": id,
                "owner": owner,
                "published_at": "2026-01-01T10:00:00.000Z",
                "active_until": "2026-01-01T12:00:00.000Z",
                "content": {"want": want},
                "series": null,
                "serves": serves,
                "state": "active",
                "ended_at": null,
            })
        };
        let summary =
            json!({"answers": {"yes": 1, "no": 0, "none": 2}, "findings": 3, "slots_open": 0});
        let starter = "11111111-1111-1111-1111-111111111111";
        let thread = json!({
            "order": order(starter, "john", Value::Null, json!(query)),
            "summary": summary,
            "serving": [{
                "order": order("22222222-2222-2222-2222-222222222222", "jane", json!(starter), json!("Tyres")),
                "summary": summary,
                "serving": [],
            }],
        });

        axum::Json(
            json!({"items": [thread], "offset": 0, "limit": 50, "total": 7, "events_seq": 42}),
        )
    }

    async fn broker(secret: &str) -> HttpBroker {
        let router = Router::new()
            .route("/counterparties", get(counterparties))
            .route("/schedules/{schedule}/run", post(run))
            .route("/findings", get(findings))
            .route("/orders", post(refused_write))
            .route(
                "/schedules/{schedule}",
                put(refused_write).delete(|| async { StatusCode::NO_CONTENT }),
            )
            .route("/events", get(events))
            .route("/orders/{order}", get(order))
            .route("/threads", get(threads))
            .route("/orders/{order}/slots/{n}/files/{*name}", get(file));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(axum::serve(listener, router).into_future());

        broker_at(Url::parse(&format!("http://{address}/")).unwrap(), secret).await
    }

    #[tokio::test]
    async fn reads_findings_with_the_filter_and_window_it_was_given() {
        let broker = broker("big-secret").await;
        let filter = FindingFilter::new(
            Some(OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"))),
            Some(ScheduleId::new(uuid!(
                "33333333-3333-3333-3333-333333333333"
            ))),
            Some(ClientId::new("jane".to_string())),
            Some("red bike & co".to_string()),
        );

        let listed = broker.findings(&filter, Window::new(20, 10)).await.unwrap();

        let read: Vec<_> = listed
            .items()
            .iter()
            .map(|finding| {
                (
                    finding.envelope().title(),
                    finding.envelope().reference(),
                    finding.files()[0].name().as_str(),
                    finding.posted_seq(),
                )
            })
            .collect();
        assert_eq!(
            read,
            [(
                "order=11111111-1111-1111-1111-111111111111&series=33333333-3333-3333-3333-333333333333&counterparty=jane&ref=red+bike+%26+co&offset=20&limit=10",
                Some("bike-1"),
                "photos/1.jpg",
                Seq::new(7),
            )]
        );
        assert_eq!((listed.total(), listed.events_seq()), (30, Seq::new(42)));
    }

    #[tokio::test]
    async fn reads_threads_in_the_state_asked_each_order_under_the_one_it_serves() {
        let broker = broker("big-secret").await;

        let listed = broker.threads(Some(OrderState::Active), Window::new(0, 50)).await.unwrap();

        let starter = &listed.items()[0];
        let read = [starter, &starter.serving()[0]].map(|thread| {
            (
                thread.order().owner().as_str(),
                thread.order().serves(),
                thread.order().content().text(),
                thread.summary().findings(),
                thread.below(),
            )
        });
        assert_eq!(
            read,
            [
                (
                    "john",
                    None,
                    r#"{"want":"offset=0&limit=50&state=active"}"#,
                    3,
                    1
                ),
                (
                    "jane",
                    Some(OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"))),
                    r#"{"want":"Tyres"}"#,
                    3,
                    0
                ),
            ]
        );
        assert_eq!((listed.total(), listed.events_seq()), (7, Seq::new(42)));
    }

    #[tokio::test]
    async fn names_each_way_the_broker_can_fail_a_read() {
        let reachable = broker("big-secret").await;
        let refused = broker("wrong-secret").await;
        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_url = Url::parse(&format!("http://{}/", closed.local_addr().unwrap())).unwrap();
        drop(closed);
        let unreachable = broker_at(closed_url.clone(), "big-secret").await;
        let missing = FindingFilter::new(
            None,
            Some(ScheduleId::new(uuid!(
                "44444444-4444-4444-4444-444444444444"
            ))),
            None,
            None,
        );
        let order = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let crash = FileName::new("crash.png".to_string()).unwrap();

        let token =
            refused.findings(&FindingFilter::default(), Window::new(0, 1)).await.err().unwrap();
        let not_found = reachable.findings(&missing, Window::new(0, 1)).await.err().unwrap();
        let crashed = reachable.file(order, 1, &crash).await.err().unwrap();
        let down =
            unreachable.findings(&FindingFilter::default(), Window::new(0, 1)).await.err().unwrap();

        assert_eq!(token.to_string(), "the broker refuses john's token");
        assert_eq!(not_found.to_string(), "not_found: no schedule 44444444");
        assert_eq!(
            crashed.to_string(),
            "the broker's answer to /orders/11111111-1111-1111-1111-111111111111/slots/1/files/crash.png (500 Internal Server Error) can't be read: error decoding response body: EOF while parsing a value at line 1 column 0"
        );
        let BrokerError::Unreachable { broker, reason } = down else {
            panic!("a closed port is unreachable");
        };
        assert_eq!(broker, closed_url);
        assert!(reason.contains("Connection refused"), "{reason}");
    }

    #[tokio::test]
    async fn streams_a_file_whose_name_runs_over_several_segments_or_reads_it_whole() {
        let broker = broker("big-secret").await;
        let order = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let name = FileName::new("photos/front 1 & #2.png".to_string()).unwrap();

        let streamed = broker.file(order, 3, &name).await.unwrap();
        let whole = broker.file(order, 3, &name).await.unwrap();

        let expected = "11111111-1111-1111-1111-111111111111 3 photos/front 1 & #2.png";
        assert_eq!(streamed.media_type(), "image/png");
        assert_eq!(streamed.size(), Some(expected.len() as u64));

        let chunks: Vec<_> = streamed.into_bytes().try_collect().await.unwrap();
        assert_eq!(chunks.concat(), expected.as_bytes());

        assert_eq!(whole.read_whole().await.unwrap(), expected.as_bytes());
    }

    #[tokio::test]
    async fn lists_counterparties_in_the_state_and_window_it_was_given() {
        let broker = broker("big-secret").await;

        let registered = broker
            .counterparties(Some(CounterpartyState::Registered), Window::new(20, 2))
            .await
            .unwrap();
        let any = broker.counterparties(None, Window::new(0, 2)).await.unwrap();

        let listed: Vec<_> = registered
            .items()
            .iter()
            .map(|counterparty| {
                (
                    counterparty.id().as_str(),
                    counterparty.title(),
                    counterparty.description(),
                    counterparty.registered_at(),
                    counterparty.state(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                (
                    "big-shop",
                    "state=registered&offset=20&limit=2",
                    Some("Lamps and kettles"),
                    time::macros::datetime!(2026-01-01 09:00 UTC),
                    CounterpartyState::Registered,
                ),
                (
                    "flea-market",
                    "Flea market",
                    None,
                    time::macros::datetime!(2026-01-01 08:00 UTC),
                    CounterpartyState::Unregistered,
                ),
            ]
        );

        let titles: Vec<_> = any.items().iter().map(Counterparty::title).collect();
        assert_eq!(titles, ["offset=0&limit=2", "Flea market"]);
    }

    #[tokio::test]
    async fn runs_a_schedule_under_the_order_id_its_owner_chose() {
        let broker = broker("big-secret").await;
        let schedule = ScheduleId::new(uuid!("66666666-6666-6666-6666-666666666666"));
        let order = OrderId::new(uuid!("77777777-7777-7777-7777-777777777777"));

        let ran = broker.run_schedule(schedule, order).await.unwrap();

        assert_eq!(
            (
                ran.value().id(),
                ran.value().current_order(),
                ran.events_seq()
            ),
            (schedule, Some(order), Seq::new(43))
        );
        assert_eq!(
            ran.value().last_error(),
            Some(r#"{"order":"77777777-7777-7777-7777-777777777777"}"#)
        );
    }

    #[tokio::test]
    async fn follows_the_log_from_the_end_a_read_past_it_names_reading_each_event_on_its_own() {
        let broker = broker("big-secret").await;

        let end = broker.log_end().await.unwrap();
        let page = broker.events(&end, 1000).await.unwrap();

        let read: Vec<_> = page
            .events()
            .iter()
            .map(|event| {
                let Err(unreadable) = event.kind() else {
                    panic!("the mocked log serves only events this owner can't read");
                };
                format!(
                    "{}: {} can't be read: {}",
                    event.seq().value(),
                    unreadable.name(),
                    unreadable.reason()
                )
            })
            .collect();
        assert_eq!(
            end,
            Cursor::new(Seq::new(40), LogId::new("big-log".to_string()))
        );
        assert_eq!(
            read,
            [
                "41: finding.posted can't be read: missing field `envelope` at line 1 column 104",
                "42: after=40&log_id=big-log&limit=1000 can't be read: this owner doesn't know this type of event",
            ]
        );
        assert_eq!(
            page.into_parts().1,
            Cursor::new(Seq::new(42), LogId::new("big-log".to_string()))
        );
    }

    #[tokio::test]
    async fn reads_an_order_with_its_content_exactly_as_sent() {
        let broker = broker("big-secret").await;

        let cancelled = broker
            .order(OrderId::new(uuid!("11111111-1111-1111-1111-111111111111")))
            .await
            .unwrap();
        let contradicted =
            broker.order(OrderId::new(uuid!("22222222-2222-2222-2222-222222222222"))).await;

        let offers: Vec<_> = cancelled
            .offers()
            .iter()
            .map(|offer| (offer.counterparty().as_str(), offer.answered().cloned()))
            .collect();
        assert_eq!(
            cancelled.order().content().text(),
            r#"{"want": "Red bicycle",  "max_price":1.50e3}"#
        );
        assert_eq!(
            cancelled.order().end(),
            Some(OrderEnd::Cancelled {
                at: time::macros::datetime!(2026-01-01 11:00 UTC)
            })
        );
        assert_eq!(
            offers,
            [(
                "joe",
                Some(Answered::new(
                    Answer::No,
                    Some("Only sells cars".to_string()),
                    time::macros::datetime!(2026-01-01 10:02 UTC)
                ))
            )]
        );
        assert_eq!(
            (cancelled.summary().no(), cancelled.events_seq()),
            (1, Seq::new(42))
        );
        assert_eq!(
            contradicted.err().map(|error| error.to_string()),
            Some(
                "the broker's answer to /orders/22222222-2222-2222-2222-222222222222 (200 OK) can't be read: order 22222222-2222-2222-2222-222222222222 is active but ended at 2026-01-01 11:00:00.0 +00:00:00".to_string()
            )
        );
    }

    #[tokio::test]
    async fn puts_only_a_schedules_terms_and_ends_it_with_a_delete() {
        let broker = broker("big-secret").await;
        let schedule = ScheduleId::new(uuid!("66666666-6666-6666-6666-666666666666"));
        let terms = ScheduleTerms::new(
            Content::typed(r#"{"want": "Green lamp",  "max_price":4e1}"#.to_string()).unwrap(),
            "0 9 * * mon".to_string(),
            "P7D".to_string(),
        );

        let refused = broker.save_schedule(schedule, &terms).await;
        let ended = broker.end_schedule(schedule).await;

        assert_eq!(
            refused.err().map(|error| error.to_string()),
            Some(
                r#"invalid: PUT {"template":{"want": "Green lamp",  "max_price":4e1},"cron":"0 9 * * mon","active_for":"P7D"}"#.to_string()
            )
        );
        assert_eq!(ended.ok(), Some(()));
    }

    #[tokio::test]
    async fn publishes_the_content_exactly_as_typed() {
        let broker = broker("big-secret").await;
        let content =
            Content::typed(r#"{"want": "Red bicycle",  "max_price":1.50e3}"#.to_string()).unwrap();
        let order = NewOrder::new(
            OrderId::new(uuid!("55555555-5555-5555-5555-555555555555")),
            time::macros::datetime!(2026-01-02 18:30 UTC),
            content,
        );

        let refused = broker.publish(&order).await;

        assert_eq!(
            refused.err().map(|error| error.to_string()),
            Some(
                r#"invalid: POST {"id":"55555555-5555-5555-5555-555555555555","active_until":"2026-01-02T18:30:00Z","content":{"want": "Red bicycle",  "max_price":1.50e3}}"#.to_string()
            )
        );
    }
}
