use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::broker::{Broker, BrokerError, Connection, Seq};
use crate::config::Token;
use crate::startup_error::StartupError;

pub struct HttpBroker {
    connection: Connection,
    token: Token,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct EventsSeqIn {
    events_seq: u64,
}

#[derive(Deserialize)]
struct RefusalIn {
    error: String,
    message: String,
}

impl HttpBroker {
    pub fn new(connection: Connection, token: Token) -> Result<Self, StartupError> {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build()?;

        Ok(Self {
            connection,
            token,
            http,
        })
    }

    async fn read<T: DeserializeOwned>(&self, path: &str) -> Result<T, BrokerError> {
        let unreadable = |error: reqwest::Error| BrokerError::Unreadable {
            path: path.to_string(),
            reason: reason(error),
        };

        let url = format!("{}{path}", self.connection.broker());
        let sent = self.http.get(url).bearer_auth(self.token.secret()).send().await;
        let response = sent.map_err(|error| BrokerError::Unreachable {
            broker: self.connection.broker().to_string(),
            reason: reason(error),
        })?;

        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(BrokerError::TokenRefused {
                client: self.connection.client().to_string(),
            });
        }
        if !status.is_success() {
            let refusal: RefusalIn = response.json().await.map_err(unreadable)?;
            return Err(BrokerError::Refused {
                status: status.as_u16(),
                code: refusal.error,
                message: refusal.message,
            });
        }

        response.json().await.map_err(unreadable)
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
    async fn log_end(&self) -> Result<Seq, BrokerError> {
        let read: EventsSeqIn = self.read("/finders?limit=1").await?;

        Ok(Seq::new(read.events_seq))
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::get;
    use tokio::net::TcpListener;

    use super::*;

    async fn finders(
        headers: HeaderMap,
    ) -> (StatusCode, [(&'static str, &'static str); 1], &'static str) {
        let json = [(CONTENT_TYPE.as_str(), "application/json")];
        if headers.get(AUTHORIZATION).is_some_and(|value| value == "Bearer big-secret") {
            let page = r#"{"items": [], "offset": 0, "limit": 1, "total": 0, "events_seq": 42}"#;
            return (StatusCode::OK, json, page);
        }

        let refusal = r#"{"error": "unauthorized", "message": "unknown token"}"#;
        (StatusCode::UNAUTHORIZED, json, refusal)
    }

    fn broker(address: &str, secret: &str) -> HttpBroker {
        let connection = Connection::new(format!("http://{address}"), "ui-seeker".to_string());

        HttpBroker::new(connection, Token::new(secret.to_string())).unwrap()
    }

    #[tokio::test]
    async fn reads_the_log_end_and_names_a_refused_token_and_a_broker_it_cannot_reach() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(
            axum::serve(listener, Router::new().route("/finders", get(finders))).into_future(),
        );

        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_address = closed.local_addr().unwrap().to_string();
        drop(closed);

        let read = broker(&address, "big-secret").log_end().await;
        let refused = broker(&address, "wrong-secret").log_end().await;
        let unreachable = broker(&closed_address, "big-secret").log_end().await;

        assert_eq!(read.unwrap(), Seq::new(42));
        assert_eq!(
            refused.unwrap_err().to_string(),
            "the broker refuses ui-seeker's token"
        );
        let Err(BrokerError::Unreachable { broker, reason }) = unreachable else {
            panic!("a closed port is unreachable");
        };
        assert_eq!(broker, format!("http://{closed_address}"));
        assert!(reason.contains("Connection refused"), "{reason}");
    }
}
