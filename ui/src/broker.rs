use async_trait::async_trait;
use axum::body::Bytes;
use axum::http::{HeaderValue, StatusCode};
use futures_util::stream::BoxStream;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Url;
use serde::Deserialize;
use time::OffsetDateTime;

#[async_trait]
pub trait Broker: Send + Sync {
    fn connection(&self) -> &Connection;

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError>;

    async fn file(
        &self,
        order: &OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    broker: Url,
    client: ClientId,
}

impl Connection {
    pub fn new(broker: Url, client: ClientId) -> Self {
        Self { broker, client }
    }

    pub fn broker(&self) -> &Url {
        &self.broker
    }

    pub fn client(&self) -> &ClientId {
        &self.client
    }
}

const PATH_SEGMENT: &AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Seq(u64);

impl Seq {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct OrderId(String);

impl OrderId {
    pub fn new(id: String) -> Self {
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn path_segment(&self) -> String {
        utf8_percent_encode(&self.0, PATH_SEGMENT).to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct ScheduleId(String);

impl ScheduleId {
    pub fn new(id: String) -> Self {
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct ClientId(String);

impl ClientId {
    pub fn new(id: String) -> Self {
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct FileName(String);

impl FileName {
    pub fn new(name: String) -> Self {
        Self(name)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn path(&self) -> String {
        self.0
            .split('/')
            .map(|segment| utf8_percent_encode(segment, PATH_SEGMENT).to_string())
            .collect::<Vec<_>>()
            .join("/")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    offset: u64,
    limit: u64,
}

impl Window {
    pub fn new(offset: u64, limit: u64) -> Self {
        Self { offset, limit }
    }

    pub fn offset(self) -> u64 {
        self.offset
    }

    pub fn limit(self) -> u64 {
        self.limit
    }
}

#[derive(Deserialize)]
pub struct Listed<T> {
    items: Vec<T>,
    total: u64,
    events_seq: Seq,
}

impl<T> Listed<T> {
    pub fn new(items: Vec<T>, total: u64, events_seq: Seq) -> Self {
        Self {
            items,
            total,
            events_seq,
        }
    }

    pub fn items(&self) -> &[T] {
        &self.items
    }

    pub fn into_items(self) -> Vec<T> {
        self.items
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn events_seq(&self) -> Seq {
        self.events_seq
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindingFilter {
    order: Option<OrderId>,
    series: Option<ScheduleId>,
    finder: Option<ClientId>,
    reference: Option<String>,
}

impl FindingFilter {
    pub fn new(
        order: Option<OrderId>,
        series: Option<ScheduleId>,
        finder: Option<ClientId>,
        reference: Option<String>,
    ) -> Self {
        Self {
            order,
            series,
            finder,
            reference,
        }
    }

    pub fn by_finder(finder: ClientId) -> Self {
        Self {
            finder: Some(finder),
            ..Self::default()
        }
    }

    pub fn by_reference(reference: String) -> Self {
        Self {
            reference: Some(reference),
            ..Self::default()
        }
    }

    pub fn order(&self) -> Option<&OrderId> {
        self.order.as_ref()
    }

    pub fn series(&self) -> Option<&ScheduleId> {
        self.series.as_ref()
    }

    pub fn finder(&self) -> Option<&ClientId> {
        self.finder.as_ref()
    }

    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub fn pairs(&self) -> Vec<(&'static str, &str)> {
        [
            ("order", self.order.as_ref().map(OrderId::as_str)),
            ("series", self.series.as_ref().map(ScheduleId::as_str)),
            ("finder", self.finder.as_ref().map(ClientId::as_str)),
            ("ref", self.reference.as_deref()),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect()
    }
}

#[derive(Debug, Deserialize)]
pub struct Finding {
    order_id: OrderId,
    n: u64,
    holder: ClientId,
    files: Vec<StoredFile>,
    envelope: Envelope,
    posted_seq: Seq,
}

impl Finding {
    pub fn order_id(&self) -> &OrderId {
        &self.order_id
    }

    pub fn n(&self) -> u64 {
        self.n
    }

    pub fn holder(&self) -> &ClientId {
        &self.holder
    }

    pub fn files(&self) -> &[StoredFile] {
        &self.files
    }

    pub fn envelope(&self) -> &Envelope {
        &self.envelope
    }

    pub fn posted_seq(&self) -> Seq {
        self.posted_seq
    }
}

#[derive(Debug, Deserialize)]
pub struct Envelope {
    #[serde(with = "time::serde::rfc3339")]
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

impl Envelope {
    pub fn observed_at(&self) -> OffsetDateTime {
        self.observed_at
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn web_url(&self) -> Option<&str> {
        let url = self.url.as_deref()?;
        let scheme = url.split_once("://")?.0.to_ascii_lowercase();

        match scheme.as_str() {
            "http" | "https" => Some(url),
            _ => None,
        }
    }

    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }
}

#[derive(Debug, Deserialize)]
pub struct StoredFile {
    name: FileName,
    media_type: String,
    size: u64,
}

impl StoredFile {
    pub fn name(&self) -> &FileName {
        &self.name
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn is_image(&self) -> bool {
        self.media_type.starts_with("image/")
    }
}

pub struct FileDownload {
    media_type: HeaderValue,
    size: Option<u64>,
    bytes: BoxStream<'static, Result<Bytes, BrokerError>>,
}

impl FileDownload {
    pub fn new(
        media_type: HeaderValue,
        size: Option<u64>,
        bytes: BoxStream<'static, Result<Bytes, BrokerError>>,
    ) -> Self {
        Self {
            media_type,
            size,
            bytes,
        }
    }

    pub fn media_type(&self) -> &HeaderValue {
        &self.media_type
    }

    pub fn size(&self) -> Option<u64> {
        self.size
    }

    pub fn into_bytes(self) -> BoxStream<'static, Result<Bytes, BrokerError>> {
        self.bytes
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("the broker at {broker} can't be reached: {reason}")]
    Unreachable { broker: Url, reason: String },
    #[error("the broker refuses {}'s token", .client.as_str())]
    TokenRefused { client: ClientId },
    #[error("{code}: {message}")]
    Refused {
        status: StatusCode,
        code: String,
        message: String,
    },
    #[error("the broker's answer to {path} ({status}) can't be read: {reason}")]
    Unreadable {
        path: String,
        status: StatusCode,
        reason: String,
    },
}
