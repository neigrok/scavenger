use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{StreamExt, TryStreamExt};
use reqwest::header::CONTENT_TYPE;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;

use crate::broker::findings::{FileDownload, Finding, FindingFilter};
use crate::broker::ids::{FileName, LogId, OrderId, Seq};
use crate::broker::log::{Cursor, EventPage};
use crate::broker::port::{Broker, BrokerError, Connection, Listed, Window};
use crate::broker::wire::{EventPageIn, EventsSeqIn, FindingIn, ListedIn, RefusalIn};
use crate::config::Token;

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

    fn get(&self, path: &str) -> RequestBuilder {
        let mut url = self.connection.broker().clone();
        url.set_path(path);

        self.http.get(url).bearer_auth(self.token.secret())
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

    async fn read<T: DeserializeOwned>(
        &self,
        path: &str,
        request: RequestBuilder,
    ) -> Result<T, BrokerError> {
        let response = self.answer(path, request).await?;

        let status = response.status();
        response.json().await.map_err(|error| BrokerError::Unreadable {
            path: path.to_string(),
            status,
            reason: reason(error),
        })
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

    async fn log_end(&self) -> Result<Seq, BrokerError> {
        let path = "/findings";
        let request = self.get(path).query(&[("limit", 1)]).timeout(Duration::from_secs(10));

        let read: EventsSeqIn = self.read(path, request).await?;
        Ok(Seq::new(read.events_seq))
    }

    async fn events(&self, cursor: &Cursor) -> Result<EventPage, BrokerError> {
        let path = "/events";
        let mut request =
            self.get(path).query(&[("after", cursor.after().value()), ("limit", 1000)]);
        if let Some(log_id) = cursor.log_id() {
            request = request.query(&[("log_id", log_id.as_str())]);
        }
        let request = request.timeout(Duration::from_secs(45));

        let page: EventPageIn = self.read(path, request).await?;
        EventPage::try_from(page).map_err(|error| BrokerError::Unreadable {
            path: path.to_string(),
            status: StatusCode::OK,
            reason: error.to_string(),
        })
    }

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError> {
        let path = "/findings";
        let request = self
            .get(path)
            .query(&filter.pairs())
            .query(&[("offset", window.offset()), ("limit", window.limit())])
            .timeout(Duration::from_secs(10));

        let listed: ListedIn<FindingIn> = self.read(path, request).await?;
        Listed::try_from(listed).map_err(|error| BrokerError::Unreadable {
            path: path.to_string(),
            status: StatusCode::OK,
            reason: error.to_string(),
        })
    }

    async fn file(
        &self,
        order: OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError> {
        let path = format!("/orders/{}/slots/{n}/files/{}", order.uuid(), name.path());
        let response = self.answer(&path, self.get(&path)).await?;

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
    use axum::routing::get;
    use reqwest::Url;
    use serde_json::{Value, json};
    use tokio::net::TcpListener;
    use uuid::uuid;

    use super::*;
    use crate::broker::ids::{ClientId, ScheduleId, Seq};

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
            "holder": "finder-one",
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
        let connection = Connection::new(url, ClientId::new("ui-seeker".to_string()));

        HttpBroker::new(connection, Token::new(secret.to_string())).unwrap()
    }

    async fn broker(secret: &str) -> HttpBroker {
        let router = Router::new()
            .route("/findings", get(findings))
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
            Some(ClientId::new("finder-one".to_string())),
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
                "order=11111111-1111-1111-1111-111111111111&series=33333333-3333-3333-3333-333333333333&finder=finder-one&ref=red+bike+%26+co&offset=20&limit=10",
                Some("bike-1"),
                "photos/1.jpg",
                Seq::new(7),
            )]
        );
        assert_eq!((listed.total(), listed.events_seq()), (30, Seq::new(42)));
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

        assert_eq!(token.to_string(), "the broker refuses ui-seeker's token");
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
    async fn streams_a_file_whose_name_runs_over_several_segments() {
        let broker = broker("big-secret").await;
        let order = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let name = FileName::new("photos/front 1 & #2.png".to_string()).unwrap();

        let download = broker.file(order, 3, &name).await.unwrap();

        assert_eq!(download.media_type(), "image/png");
        let expected = "11111111-1111-1111-1111-111111111111 3 photos/front 1 & #2.png";
        assert_eq!(download.size(), Some(expected.len() as u64));
        let chunks: Vec<_> = download.into_bytes().try_collect().await.unwrap();
        assert_eq!(chunks.concat(), expected.as_bytes());
    }
}
