use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::broker::findings::{Envelope, Finding, StoredFile};
use crate::broker::ids::{ClientId, FileName, InvalidFileName, OrderId, Seq};
use crate::broker::port::Listed;

#[derive(Deserialize)]
pub struct RefusalIn {
    pub error: String,
    pub message: String,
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
