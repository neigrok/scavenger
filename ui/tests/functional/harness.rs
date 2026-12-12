use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;
use ui::{Broker, BrokerError, Connection, Seq, Ui};

pub struct FakeBroker {
    log_end: Option<u64>,
}

impl FakeBroker {
    pub fn at(seq: u64) -> Self {
        Self { log_end: Some(seq) }
    }

    pub fn down() -> Self {
        Self { log_end: None }
    }
}

#[async_trait]
impl Broker for FakeBroker {
    async fn log_end(&self) -> Result<Seq, BrokerError> {
        match self.log_end {
            Some(seq) => Ok(Seq::new(seq)),
            None => Err(BrokerError::Unreachable {
                broker: "http://broker.test".to_string(),
                reason: "connection refused".to_string(),
            }),
        }
    }
}

pub async fn get(broker: FakeBroker, path: &str) -> (StatusCode, Vec<String>) {
    let connection = Connection::new("http://broker.test".to_string(), "ui-seeker".to_string());
    let router = Ui::new(connection, Arc::new(broker)).router();

    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let html = std::str::from_utf8(&body).unwrap();

    (status, visible_text(html))
}

pub fn visible_text(html: &str) -> Vec<String> {
    html.split('<')
        .filter_map(|piece| piece.split_once('>'))
        .map(|(_, text)| text.trim())
        .filter(|text| !text.is_empty())
        .map(|text| {
            text.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&amp;", "&")
        })
        .collect()
}
