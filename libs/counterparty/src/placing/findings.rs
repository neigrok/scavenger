use bytes::Bytes;
use futures_util::TryStreamExt;
use futures_util::stream::BoxStream;
use reqwest::header::HeaderValue;
use time::OffsetDateTime;

use crate::placing::ids::{ClientId, FileName, OrderId, ScheduleId, Seq};
use crate::placing::port::BrokerError;

#[derive(Clone, Debug)]
pub struct Finding {
    order_id: OrderId,
    n: u64,
    holder: ClientId,
    files: Vec<StoredFile>,
    envelope: Envelope,
    posted_seq: Seq,
}

impl Finding {
    pub fn new(
        order_id: OrderId,
        n: u64,
        holder: ClientId,
        files: Vec<StoredFile>,
        envelope: Envelope,
        posted_seq: Seq,
    ) -> Self {
        Self {
            order_id,
            n,
            holder,
            files,
            envelope,
            posted_seq,
        }
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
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

#[derive(Clone, Debug)]
pub struct Envelope {
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    reference: Option<String>,
}

impl Envelope {
    pub fn new(
        observed_at: OffsetDateTime,
        title: String,
        url: Option<String>,
        reference: Option<String>,
    ) -> Self {
        Self {
            observed_at,
            title,
            url,
            reference,
        }
    }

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

#[derive(Clone, Debug)]
pub struct StoredFile {
    name: FileName,
    media_type: String,
    size: u64,
    sha256: String,
    role: Option<String>,
}

impl StoredFile {
    pub fn new(
        name: FileName,
        media_type: String,
        size: u64,
        sha256: String,
        role: Option<String>,
    ) -> Self {
        Self {
            name,
            media_type,
            size,
            sha256,
            role,
        }
    }

    pub fn name(&self) -> &FileName {
        &self.name
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    // what the counterparty says the file is: its record, a message, a photo
    pub fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }

    pub fn is_image(&self) -> bool {
        self.media_type.starts_with("image/")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindingFilter {
    order: Option<OrderId>,
    series: Option<ScheduleId>,
    counterparty: Option<ClientId>,
    reference: Option<String>,
}

impl FindingFilter {
    pub fn new(
        order: Option<OrderId>,
        series: Option<ScheduleId>,
        counterparty: Option<ClientId>,
        reference: Option<String>,
    ) -> Self {
        Self {
            order,
            series,
            counterparty,
            reference,
        }
    }

    pub fn by_order(order: OrderId) -> Self {
        Self {
            order: Some(order),
            ..Self::default()
        }
    }

    pub fn by_counterparty(counterparty: ClientId) -> Self {
        Self {
            counterparty: Some(counterparty),
            ..Self::default()
        }
    }

    pub fn by_reference(reference: String) -> Self {
        Self {
            reference: Some(reference),
            ..Self::default()
        }
    }

    pub fn admits(&self, posted: &FindingPosted) -> bool {
        let order = self.order.is_none_or(|order| order == posted.order_id);
        let series = self.series.is_none() || self.series == posted.series;
        let counterparty = self
            .counterparty
            .as_ref()
            .is_none_or(|counterparty| *counterparty == posted.counterparty);
        let reference =
            self.reference.is_none() || self.reference.as_deref() == posted.envelope.reference();

        order && series && counterparty && reference
    }

    pub fn is_empty(&self) -> bool {
        self.pairs().is_empty()
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        [
            ("order", self.order.map(|order| order.uuid().to_string())),
            (
                "series",
                self.series.map(|series| series.uuid().to_string()),
            ),
            (
                "counterparty",
                self.counterparty.as_ref().map(|counterparty| counterparty.as_str().to_string()),
            ),
            ("ref", self.reference.clone()),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect()
    }
}

#[derive(Clone, Debug)]
pub struct FindingPosted {
    order_id: OrderId,
    n: u64,
    counterparty: ClientId,
    series: Option<ScheduleId>,
    envelope: Envelope,
    files: Vec<StoredFile>,
}

impl FindingPosted {
    pub fn new(
        order_id: OrderId,
        n: u64,
        counterparty: ClientId,
        series: Option<ScheduleId>,
        envelope: Envelope,
        files: Vec<StoredFile>,
    ) -> Self {
        Self {
            order_id,
            n,
            counterparty,
            series,
            envelope,
            files,
        }
    }

    pub fn series(&self) -> Option<ScheduleId> {
        self.series
    }

    pub fn finding(&self, posted_seq: Seq) -> Finding {
        Finding::new(
            self.order_id,
            self.n,
            self.counterparty.clone(),
            self.files.clone(),
            self.envelope.clone(),
            posted_seq,
        )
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

    pub async fn read_whole(self) -> Result<Vec<u8>, BrokerError> {
        let chunks: Vec<Bytes> = self.bytes.try_collect().await?;

        Ok(chunks.concat())
    }
}
