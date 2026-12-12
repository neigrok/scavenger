use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use ui::{
    Answer, Broker, BrokerError, ClientId, Connection, Content, Cursor, Envelope, EventPage,
    FileDownload, FileName, Finding, FindingFilter, FollowedLog, Listed, Offer, Order, OrderEnd,
    OrderFilter, OrderId, OrderRead, ScheduleId, Seq, Slot, StoredFile, Summary, Ui, Window,
};
use uuid::Uuid;

pub struct FakeBroker {
    connection: Connection,
    findings: Option<Vec<Finding>>,
    orders: Vec<Order>,
    offers: Vec<Offer>,
    slots: Vec<Slot>,
    asked: Mutex<Vec<String>>,
}

impl FakeBroker {
    pub fn new(findings: Vec<Finding>) -> Self {
        Self {
            connection: Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("ui-seeker".to_string()),
            ),
            findings: Some(findings),
            orders: Vec::new(),
            offers: Vec::new(),
            slots: Vec::new(),
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn with_orders(orders: Vec<Order>, offers: Vec<Offer>, slots: Vec<Slot>) -> Self {
        Self {
            orders,
            offers,
            slots,
            ..Self::new(Vec::new())
        }
    }

    pub fn unreachable() -> Self {
        Self {
            findings: None,
            ..Self::new(Vec::new())
        }
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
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

    async fn log_end(&self) -> Result<Cursor, BrokerError> {
        unreachable!("pages read the followed log, never the broker's")
    }

    async fn events(&self, _: &Cursor, _: usize) -> Result<EventPage, BrokerError> {
        unreachable!("pages read the followed log, never the broker's")
    }

    async fn orders(
        &self,
        filter: &OrderFilter,
        window: Window,
    ) -> Result<Listed<Order>, BrokerError> {
        let pairs: Vec<String> =
            filter.pairs().iter().map(|(name, value)| format!("{name}={value}")).collect();
        self.asked.lock().unwrap().push(format!(
            "orders {} offset={} limit={}",
            pairs.join("&"),
            window.offset(),
            window.limit()
        ));

        let items = self
            .orders
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect();
        Ok(Listed::new(items, self.orders.len() as u64, Seq::new(500)))
    }

    async fn order(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let Some(found) = self.orders.iter().find(|stored| stored.id() == order) else {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_string(),
                message: format!("no order {}", order.uuid()),
            });
        };

        let answered = |answer: Answer| {
            self.offers.iter().filter(|offer| offer.answer() == answer).count() as u64
        };
        let summary = Summary::new(
            answered(Answer::Yes),
            answered(Answer::No),
            answered(Answer::None),
            self.offers.iter().map(Offer::findings).sum(),
            self.offers.iter().map(Offer::slots_open).sum(),
        );
        Ok(OrderRead::new(
            found.clone(),
            self.offers.clone(),
            summary,
            Seq::new(500),
        ))
    }

    async fn slots(&self, order: OrderId, window: Window) -> Result<Listed<Slot>, BrokerError> {
        self.asked.lock().unwrap().push(format!(
            "slots of {} offset={} limit={}",
            order.uuid(),
            window.offset(),
            window.limit()
        ));

        let items = self
            .slots
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect();
        Ok(Listed::new(items, self.slots.len() as u64, Seq::new(501)))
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
            .cloned()
            .collect();
        Ok(Listed::new(items, findings.len() as u64, Seq::new(500)))
    }

    async fn file(
        &self,
        order: OrderId,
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
                    order.uuid(),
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

pub struct FindingOf {
    pub order: Uuid,
    pub n: u64,
    pub finder: &'static str,
    pub title: &'static str,
    pub observed_at: OffsetDateTime,
    pub url: Option<&'static str>,
    pub reference: Option<&'static str>,
    pub files: Vec<(&'static str, &'static str, u64)>,
    pub posted_seq: u64,
}

impl FindingOf {
    pub fn build(self) -> Finding {
        let files = self
            .files
            .into_iter()
            .map(|(name, media_type, size)| {
                StoredFile::new(
                    FileName::new(name.to_string()).unwrap(),
                    media_type.to_string(),
                    size,
                )
            })
            .collect();
        let envelope = Envelope::new(
            self.observed_at,
            self.title.to_string(),
            self.url.map(str::to_string),
            self.reference.map(str::to_string),
        );

        Finding::new(
            OrderId::new(self.order),
            self.n,
            ClientId::new(self.finder.to_string()),
            files,
            envelope,
            Seq::new(self.posted_seq),
        )
    }
}

pub struct OrderOf {
    pub id: Uuid,
    pub seeker: &'static str,
    pub series: Option<Uuid>,
    pub published_at: OffsetDateTime,
    pub active_until: OffsetDateTime,
    pub content: &'static str,
    pub end: Option<OrderEnd>,
}

impl OrderOf {
    pub fn build(self) -> Order {
        Order::new(
            OrderId::new(self.id),
            ClientId::new(self.seeker.to_string()),
            self.series.map(ScheduleId::new),
            self.published_at,
            self.active_until,
            Content::new(self.content.to_string()),
            self.end,
        )
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl Reply {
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
        links(main)
    }

    pub fn titles(&self) -> Vec<String> {
        self.body
            .split("<h2>")
            .skip(1)
            .filter_map(|piece| piece.split_once("</h2>").map(|(title, _)| unescaped(title)))
            .collect()
    }

    pub fn live(&self) -> Option<String> {
        let (_, live) = self.body.split_once("data-live=\"")?;
        let (live, _) = live.split_once('"')?;
        Some(unescaped(live))
    }

    pub fn content(&self) -> String {
        let (_, content) = self.body.split_once("<pre class=\"content\">").unwrap();
        let (content, _) = content.split_once("</pre>").unwrap();
        unescaped(content)
    }

    pub fn pager(&self) -> Vec<String> {
        let (_, pager) = self.body.split_once("<nav class=\"pager\">").unwrap();
        let (pager, _) = pager.split_once("</nav>").unwrap();
        links(pager)
    }
}

pub async fn get(broker: Arc<FakeBroker>, path: &str) -> Reply {
    let log = Arc::new(FollowedLog::new(1000));
    let request = Request::get(path).body(Body::empty()).unwrap();

    send(broker, log, request).await
}

pub async fn listen(
    log: Arc<FollowedLog>,
    path: &str,
    last_event_id: Option<&str>,
) -> Vec<Message> {
    let mut request = Request::get(path);
    if let Some(last_event_id) = last_event_id {
        request = request.header("last-event-id", last_event_id);
    }
    let answer = send(
        Arc::new(FakeBroker::new(Vec::new())),
        log,
        request.body(Body::empty()).unwrap(),
    )
    .await;

    answer
        .body
        .split("\n\n")
        .filter(|block| !block.is_empty() && !block.starts_with(':'))
        .map(|block| {
            let field = |name: &str| {
                block
                    .lines()
                    .filter_map(|line| line.strip_prefix(name))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Message {
                event: field("event: "),
                id: field("id: "),
                text: visible_text(&field("data: ")),
            }
        })
        .collect()
}

#[derive(Debug, PartialEq)]
pub struct Message {
    pub event: String,
    pub id: String,
    pub text: Vec<String>,
}

async fn send(broker: Arc<FakeBroker>, log: Arc<FollowedLog>, request: Request<Body>) -> Reply {
    let stopping = CancellationToken::new();
    stopping.cancel();
    let router = Ui::new(broker, log, stopping).router();

    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();

    Reply {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

fn visible_text(html: &str) -> Vec<String> {
    html.split('<')
        .filter_map(|piece| piece.split_once('>'))
        .map(|(_, text)| text.trim())
        .filter(|text| !text.is_empty())
        .map(unescaped)
        .collect()
}

fn links(html: &str) -> Vec<String> {
    html.split('<')
        .filter_map(|tag| tag.split_once('>').map(|(inside, _)| inside))
        .flat_map(|inside| inside.split(' '))
        .filter_map(|attribute| {
            attribute.strip_prefix("href=\"").or_else(|| attribute.strip_prefix("src=\""))
        })
        .map(|value| unescaped(value.trim_end_matches('"')))
        .collect()
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}
