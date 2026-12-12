use axum::body::Bytes;
use axum::http::HeaderValue;
use futures_util::stream::BoxStream;
use time::OffsetDateTime;

use crate::broker::ids::{ClientId, FileName, OrderId, ScheduleId, Seq};
use crate::broker::port::BrokerError;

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
pub struct Slot {
    order_id: OrderId,
    n: u64,
    holder: ClientId,
    files: Vec<StoredFile>,
    reserved_at: OffsetDateTime,
    end: Option<SlotEnd>,
}

#[derive(Clone, Debug)]
pub enum SlotEnd {
    Ready {
        at: OffsetDateTime,
        envelope: Envelope,
        posted_seq: Seq,
    },
    Released {
        at: OffsetDateTime,
    },
    Expired {
        at: OffsetDateTime,
    },
}

impl Slot {
    pub fn new(
        order_id: OrderId,
        n: u64,
        holder: ClientId,
        files: Vec<StoredFile>,
        reserved_at: OffsetDateTime,
        end: Option<SlotEnd>,
    ) -> Self {
        Self {
            order_id,
            n,
            holder,
            files,
            reserved_at,
            end,
        }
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

    pub fn reserved_at(&self) -> OffsetDateTime {
        self.reserved_at
    }

    pub fn end(&self) -> Option<&SlotEnd> {
        self.end.as_ref()
    }

    pub fn state_name(&self) -> &'static str {
        match self.end {
            None => "open",
            Some(SlotEnd::Ready { .. }) => "ready",
            Some(SlotEnd::Released { .. }) => "released",
            Some(SlotEnd::Expired { .. }) => "expired",
        }
    }

    pub fn finding(&self) -> Option<Finding> {
        match &self.end {
            Some(SlotEnd::Ready {
                envelope,
                posted_seq,
                ..
            }) => Some(Finding::new(
                self.order_id,
                self.n,
                self.holder.clone(),
                self.files.clone(),
                envelope.clone(),
                *posted_seq,
            )),
            Some(SlotEnd::Released { .. } | SlotEnd::Expired { .. }) | None => None,
        }
    }
}

impl SlotEnd {
    pub fn at(&self) -> OffsetDateTime {
        match self {
            SlotEnd::Ready { at, .. } | SlotEnd::Released { at } | SlotEnd::Expired { at } => *at,
        }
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
}

impl StoredFile {
    pub fn new(name: FileName, media_type: String, size: u64) -> Self {
        Self {
            name,
            media_type,
            size,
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

    pub fn is_image(&self) -> bool {
        self.media_type.starts_with("image/")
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

    pub fn admits(&self, posted: &FindingPosted) -> bool {
        let order = self.order.is_none_or(|order| order == posted.order_id);
        let series = self.series.is_none() || self.series == posted.series;
        let finder = self.finder.as_ref().is_none_or(|finder| *finder == posted.finder);
        let reference =
            self.reference.is_none() || self.reference.as_deref() == posted.envelope.reference();

        order && series && finder && reference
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
                "finder",
                self.finder.as_ref().map(|finder| finder.as_str().to_string()),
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
    finder: ClientId,
    series: Option<ScheduleId>,
    envelope: Envelope,
    files: Vec<StoredFile>,
}

impl FindingPosted {
    pub fn new(
        order_id: OrderId,
        n: u64,
        finder: ClientId,
        series: Option<ScheduleId>,
        envelope: Envelope,
        files: Vec<StoredFile>,
    ) -> Self {
        Self {
            order_id,
            n,
            finder,
            series,
            envelope,
            files,
        }
    }

    pub fn finding(&self, posted_seq: Seq) -> Finding {
        Finding::new(
            self.order_id,
            self.n,
            self.finder.clone(),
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
}
