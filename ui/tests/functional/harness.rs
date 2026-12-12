use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use ui::{
    Broker, BrokerError, ClientId, Connection, FileDownload, FileName, Finding, FindingFilter,
    Listed, OrderId, Seq, Ui, Window,
};

pub struct FakeBroker {
    connection: Connection,
    findings: Option<Vec<Value>>,
    asked: Mutex<Vec<String>>,
}

impl FakeBroker {
    pub fn new(findings: Vec<Value>) -> Self {
        Self {
            connection: Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("ui-seeker".to_string()),
            ),
            findings: Some(findings),
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn unreachable() -> Self {
        Self {
            findings: None,
            ..Self::new(Vec::new())
        }
    }

    fn unreachable_error(&self) -> BrokerError {
        BrokerError::Unreachable {
            broker: self.connection.broker().clone(),
            reason: "connection refused".to_string(),
        }
    }
}

#[async_trait]
impl Broker for FakeBroker {
    fn connection(&self) -> &Connection {
        &self.connection
    }

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError> {
        let Some(findings) = &self.findings else {
            return Err(self.unreachable_error());
        };
        let pairs: Vec<String> =
            filter.pairs().iter().map(|(name, value)| format!("{name}={value}")).collect();
        self.asked.lock().unwrap().push(format!(
            "{} offset={} limit={}",
            pairs.join("&"),
            window.offset(),
            window.limit()
        ));

        let items = findings
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .map(|finding| serde_json::from_value(finding.clone()).unwrap())
            .collect();
        Ok(Listed::new(items, findings.len() as u64, Seq::new(500)))
    }

    async fn file(
        &self,
        order: &OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError> {
        if self.findings.is_none() {
            return Err(self.unreachable_error());
        }
        if name.as_str() != "photos/front 1.jpg" {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_string(),
                message: format!(
                    "order {} has no file {} in slot {n}",
                    order.as_str(),
                    name.as_str()
                ),
            });
        }

        let chunks = vec![
            Ok(Bytes::from_static(b"jpeg ")),
            Ok(Bytes::from_static(b"bytes")),
        ];
        Ok(FileDownload::new(
            HeaderValue::from_static("image/jpeg"),
            Some(10),
            futures_util::stream::iter(chunks).boxed(),
        ))
    }
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl Answer {
    pub fn header(&self) -> Vec<String> {
        let (header, _) = self.body.split_once("<main>").unwrap();
        visible_text(header)
    }

    pub fn main(&self) -> Vec<String> {
        let (_, main) = self.body.split_once("<main>").unwrap();
        visible_text(main)
    }

    pub fn links(&self) -> Vec<String> {
        let (_, main) = self.body.split_once("<main>").unwrap();
        main.split('<')
            .filter_map(|tag| tag.split_once('>').map(|(inside, _)| inside))
            .flat_map(|inside| inside.split(' '))
            .filter_map(|attribute| {
                attribute.strip_prefix("href=\"").or_else(|| attribute.strip_prefix("src=\""))
            })
            .map(|value| unescaped(value.trim_end_matches('"')))
            .collect()
    }
}

pub async fn get(broker: Arc<FakeBroker>, path: &str) -> Answer {
    let router = Ui::new(broker).router();

    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();

    Answer {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

pub fn asked(broker: &FakeBroker) -> Vec<String> {
    broker.asked.lock().unwrap().clone()
}

fn visible_text(html: &str) -> Vec<String> {
    html.split('<')
        .filter_map(|piece| piece.split_once('>'))
        .map(|(_, text)| text.trim())
        .filter(|text| !text.is_empty())
        .map(unescaped)
        .collect()
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}
