use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::broker::findings::{Envelope, Finding, FindingPosted, StoredFile};
use crate::broker::ids::{ClientId, FileName, InvalidFileName, LogId, OrderId, ScheduleId, Seq};
use crate::broker::log::{Cursor, EventKind, EventPage, LoggedEvent};
use crate::broker::port::Listed;

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error(transparent)]
    FileName(#[from] InvalidFileName),
    #[error("event {seq}'s data can't be read: {source}")]
    EventData { seq: u64, source: serde_json::Error },
}

#[derive(Deserialize)]
pub struct RefusalIn {
    pub error: String,
    pub message: String,
    pub last_seq: Option<u64>,
    pub log_id: Option<String>,
}

#[derive(Deserialize)]
pub struct EventsSeqIn {
    pub events_seq: u64,
}

#[derive(Deserialize)]
pub struct EventPageIn {
    events: Vec<LoggedEventIn>,
    next_after: u64,
    log_id: String,
}

#[derive(Deserialize)]
pub struct LoggedEventIn {
    seq: u64,
    #[serde(rename = "type")]
    kind: String,
    data: serde_json::Value,
}

#[derive(Deserialize)]
pub struct FindingPostedIn {
    order_id: Uuid,
    n: u64,
    finder: String,
    series: Option<Uuid>,
    envelope: EnvelopeIn,
    files: Vec<StoredFileIn>,
}

#[derive(Deserialize)]
pub struct ListedIn<T> {
    items: Vec<T>,
    total: u64,
    events_seq: u64,
}

#[derive(Deserialize)]
pub struct FindingIn {
    order_id: Uuid,
    n: u64,
    holder: String,
    files: Vec<StoredFileIn>,
    envelope: EnvelopeIn,
    posted_seq: u64,
}

#[derive(Deserialize)]
pub struct EnvelopeIn {
    #[serde(with = "time::serde::rfc3339")]
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

#[derive(Deserialize)]
pub struct StoredFileIn {
    name: String,
    media_type: String,
    size: u64,
}

impl TryFrom<EventPageIn> for EventPage {
    type Error = WireError;

    fn try_from(page: EventPageIn) -> Result<Self, WireError> {
        let events =
            page.events.into_iter().map(LoggedEvent::try_from).collect::<Result<_, _>>()?;
        let cursor = Cursor::new(Seq::new(page.next_after), Some(LogId::new(page.log_id)));

        Ok(EventPage::new(events, cursor))
    }
}

impl TryFrom<LoggedEventIn> for LoggedEvent {
    type Error = WireError;

    fn try_from(event: LoggedEventIn) -> Result<Self, WireError> {
        let seq = event.seq;
        if event.kind != "finding.posted" {
            return Ok(LoggedEvent::new(
                Seq::new(seq),
                EventKind::Other(event.kind),
            ));
        }

        let posted: FindingPostedIn = serde_json::from_value(event.data)
            .map_err(|source| WireError::EventData { seq, source })?;
        let kind = EventKind::FindingPosted(FindingPosted::try_from(posted)?);
        Ok(LoggedEvent::new(Seq::new(seq), kind))
    }
}

impl TryFrom<FindingPostedIn> for FindingPosted {
    type Error = InvalidFileName;

    fn try_from(posted: FindingPostedIn) -> Result<Self, InvalidFileName> {
        let files = posted.files.into_iter().map(StoredFile::try_from).collect::<Result<_, _>>()?;

        Ok(FindingPosted::new(
            OrderId::new(posted.order_id),
            posted.n,
            ClientId::new(posted.finder),
            posted.series.map(ScheduleId::new),
            Envelope::from(posted.envelope),
            files,
        ))
    }
}

impl TryFrom<ListedIn<FindingIn>> for Listed<Finding> {
    type Error = InvalidFileName;

    fn try_from(listed: ListedIn<FindingIn>) -> Result<Self, InvalidFileName> {
        let items = listed.items.into_iter().map(Finding::try_from).collect::<Result<_, _>>()?;

        Ok(Listed::new(
            items,
            listed.total,
            Seq::new(listed.events_seq),
        ))
    }
}

impl TryFrom<FindingIn> for Finding {
    type Error = InvalidFileName;

    fn try_from(finding: FindingIn) -> Result<Self, InvalidFileName> {
        let files =
            finding.files.into_iter().map(StoredFile::try_from).collect::<Result<_, _>>()?;

        Ok(Finding::new(
            OrderId::new(finding.order_id),
            finding.n,
            ClientId::new(finding.holder),
            files,
            Envelope::from(finding.envelope),
            Seq::new(finding.posted_seq),
        ))
    }
}

impl From<EnvelopeIn> for Envelope {
    fn from(envelope: EnvelopeIn) -> Self {
        Envelope::new(
            envelope.observed_at,
            envelope.title,
            envelope.url,
            envelope.reference,
        )
    }
}

impl TryFrom<StoredFileIn> for StoredFile {
    type Error = InvalidFileName;

    fn try_from(file: StoredFileIn) -> Result<Self, InvalidFileName> {
        Ok(StoredFile::new(
            FileName::new(file.name)?,
            file.media_type,
            file.size,
        ))
    }
}
