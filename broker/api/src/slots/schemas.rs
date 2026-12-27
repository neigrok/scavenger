use std::collections::BTreeMap;

use broker_actions::store::AsOf;
use broker_domain::blob::Fingerprint;
use broker_domain::event::Seq;
use broker_domain::order::{Reservation, ReservationId, SlotNumber};
use broker_domain::slot::{Contents, Envelope, FileRole, Slot, SlotEnd, SlotFile, SlotState};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};
use crate::wire::{ClientIdIn, TextIn, parsed_time, wire_time};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReservationIn {
    id: String,
    count: u32,
}

impl ReservationIn {
    pub fn id(&self) -> Result<ReservationId, ApiError> {
        parsed_reservation_id(&self.id)
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

#[derive(Serialize)]
pub struct NumbersAsOfOut {
    numbers: Vec<u64>,
    events_seq: u64,
}

impl NumbersAsOfOut {
    pub fn new(reservation: &Reservation, events_seq: Seq) -> Self {
        Self {
            numbers: reservation.numbers().iter().map(|n| n.value()).collect(),
            events_seq: events_seq.value(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlotStateIn {
    Open,
    Ready,
    Released,
    Expired,
}

impl From<SlotStateIn> for SlotState {
    fn from(state: SlotStateIn) -> Self {
        match state {
            SlotStateIn::Open => SlotState::Open,
            SlotStateIn::Ready => SlotState::Ready,
            SlotStateIn::Released => SlotState::Released,
            SlotStateIn::Expired => SlotState::Expired,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotsQueryIn {
    pub state: Option<SlotStateIn>,
    pub holder: Option<ClientIdIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvelopeIn {
    observed_at: String,
    title: TextIn,
    #[serde(default)]
    url: Option<TextIn>,
    #[serde(default, rename = "ref")]
    reference: Option<TextIn>,
    #[serde(default)]
    roles: BTreeMap<String, TextIn>,
    #[serde(default)]
    fingerprint: Option<String>,
    #[serde(default)]
    fingerprints: BTreeMap<String, String>,
}

impl EnvelopeIn {
    pub fn envelope(&self) -> Result<Envelope, ApiError> {
        let observed_at = parsed_observed_at(&self.observed_at)?;
        let fingerprint = self.fingerprint.as_deref().map(parsed_fingerprint).transpose()?;

        Ok(Envelope::new(
            observed_at,
            self.title.clone().into_string(),
            self.url.clone().map(TextIn::into_string),
            self.reference.clone().map(TextIn::into_string),
        )
        .with_fingerprint(fingerprint))
    }

    pub fn contents(&self) -> Result<Contents, ApiError> {
        let roles = self
            .roles
            .iter()
            .map(|(name, role)| (name.clone(), FileRole::new(role.clone().into_string())))
            .collect();

        let mut fingerprints = BTreeMap::new();
        for (name, text) in &self.fingerprints {
            fingerprints.insert(name.clone(), parsed_fingerprint(text)?);
        }

        Ok(Contents::new(roles, fingerprints))
    }
}

pub fn parsed_reservation_id(text: &str) -> Result<ReservationId, ApiError> {
    let Ok(id) = Uuid::parse_str(text) else {
        return Err(ApiError::new(
            ErrorCode::Invalid,
            format!("id must be a UUID, not {text:?}"),
        ));
    };

    Ok(ReservationId::new(id))
}

pub fn parsed_observed_at(text: &str) -> Result<OffsetDateTime, ApiError> {
    parsed_time(text).ok_or_else(|| {
        ApiError::new(
            ErrorCode::Invalid,
            format!(
                "observed_at must be an RFC 3339 time, like 2026-12-11T14:07:00Z, not {text:?}"
            ),
        )
    })
}

pub fn parsed_fingerprint(text: &str) -> Result<Fingerprint, ApiError> {
    Fingerprint::parse(text).ok_or_else(|| {
        ApiError::new(
            ErrorCode::Invalid,
            format!("a fingerprint is 64 lowercase hex characters, not {text:?}"),
        )
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownFilesIn {
    fingerprints: Vec<String>,
}

impl KnownFilesIn {
    pub fn fingerprints(&self) -> Result<Vec<Fingerprint>, ApiError> {
        if self.fingerprints.len() > 1000 {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!(
                    "fingerprints are asked 1000 at a time at most, not {}",
                    self.fingerprints.len()
                ),
            ));
        }

        self.fingerprints.iter().map(|text| parsed_fingerprint(text)).collect()
    }
}

#[derive(Serialize)]
struct KnownFileOut {
    fingerprint: String,
    media_type: String,
    size: u64,
}

#[derive(Serialize)]
pub struct KnownFilesAsOfOut {
    known: Vec<KnownFileOut>,
    events_seq: u64,
}

impl From<AsOf<Vec<SlotFile>>> for KnownFilesAsOfOut {
    fn from(files: AsOf<Vec<SlotFile>>) -> Self {
        let mut known = Vec::new();
        for file in files.value() {
            if let Some(fingerprint) = file.fingerprint() {
                known.push(KnownFileOut {
                    fingerprint: fingerprint.as_str().to_string(),
                    media_type: file.media_type().to_string(),
                    size: file.size(),
                });
            }
        }

        Self {
            known,
            events_seq: files.events_seq().value(),
        }
    }
}

#[derive(Serialize)]
pub struct EnvelopeOut {
    observed_at: String,
    title: String,
    url: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

impl From<&Envelope> for EnvelopeOut {
    fn from(envelope: &Envelope) -> Self {
        Self {
            observed_at: wire_time(envelope.observed_at()),
            title: envelope.title().to_string(),
            url: envelope.url().map(str::to_string),
            reference: envelope.reference().map(str::to_string),
        }
    }
}

#[derive(Serialize)]
pub struct FileOut {
    name: String,
    media_type: String,
    size: u64,
    sha256: String,
    role: Option<String>,
}

impl From<&SlotFile> for FileOut {
    fn from(file: &SlotFile) -> Self {
        Self {
            name: file.name().as_str().to_string(),
            media_type: file.media_type().to_string(),
            size: file.size(),
            sha256: file.sha256().as_str().to_string(),
            role: file.role().map(|role| role.as_str().to_string()),
        }
    }
}

#[derive(Serialize)]
pub struct FileAsOfOut {
    file: FileOut,
    events_seq: u64,
}

impl From<AsOf<SlotFile>> for FileAsOfOut {
    fn from(file: AsOf<SlotFile>) -> Self {
        Self {
            file: FileOut::from(file.value()),
            events_seq: file.events_seq().value(),
        }
    }
}

#[derive(Serialize)]
pub struct SlotOut {
    order_id: String,
    n: u64,
    holder: String,
    reservation: String,
    state: &'static str,
    files: Vec<FileOut>,
    reserved_at: String,
    closed_at: Option<String>,
    envelope: Option<EnvelopeOut>,
    posted_seq: Option<u64>,
}

impl From<&Slot> for SlotOut {
    fn from(slot: &Slot) -> Self {
        Self {
            order_id: slot.order_id().value().to_string(),
            n: slot.n().value(),
            holder: slot.holder().as_str().to_string(),
            reservation: slot.reservation().value().to_string(),
            state: slot.state().name(),
            files: slot.files().iter().map(FileOut::from).collect(),
            reserved_at: wire_time(slot.reserved_at()),
            closed_at: slot.end().map(SlotEnd::at).map(wire_time),
            envelope: slot.envelope().map(EnvelopeOut::from),
            posted_seq: slot.posted_seq().map(|seq| seq.value()),
        }
    }
}

#[derive(Serialize)]
pub struct SlotAsOfOut {
    slot: SlotOut,
    events_seq: u64,
}

impl From<AsOf<Slot>> for SlotAsOfOut {
    fn from(slot: AsOf<Slot>) -> Self {
        Self {
            slot: SlotOut::from(slot.value()),
            events_seq: slot.events_seq().value(),
        }
    }
}

pub fn parsed_slot_number(text: &str) -> Option<SlotNumber> {
    text.parse().ok().map(SlotNumber::new)
}
