use broker_actions::store::AsOf;
use broker_domain::event::Seq;
use broker_domain::order::{Reservation, ReservationId, SlotNumber};
use broker_domain::slot::{Slot, SlotEnd, SlotFile};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};
use crate::wire::wire_time;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReservationIn {
    id: String,
    count: u32,
}

impl ReservationIn {
    pub fn id(&self) -> Result<ReservationId, ApiError> {
        let Ok(id) = Uuid::parse_str(&self.id) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("id must be a UUID, not {:?}", self.id),
            ));
        };

        Ok(ReservationId::new(id))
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

#[derive(Serialize)]
pub struct FileOut {
    name: String,
    media_type: String,
    size: u64,
    sha256: String,
}

impl From<&SlotFile> for FileOut {
    fn from(file: &SlotFile) -> Self {
        Self {
            name: file.name().as_str().to_string(),
            media_type: file.media_type().to_string(),
            size: file.size(),
            sha256: file.sha256().to_string(),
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
