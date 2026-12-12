use broker_actions::events::read_events::LogPage;
use broker_actions::repositories::StoredEvent;
use broker_domain::client::ClientId;
use broker_domain::order::{Order, Reservation};
use broker_domain::schedule::ScheduleId;
use broker_domain::slot::Slot;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use time::OffsetDateTime;

use crate::api_error::{ApiError, ErrorCode};
use crate::orders::schemas::{OrderOut, SummaryOut};
use crate::slots::schemas::{EnvelopeOut, FileOut};
use crate::wire::wire_time;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsQueryIn {
    pub after: Option<u64>,
    pub types: Option<String>,
    pub log_id: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct EventOut {
    seq: u64,
    #[serde(rename = "type")]
    kind: &'static str,
    at: String,
    data: Box<RawValue>,
}

impl TryFrom<&StoredEvent> for EventOut {
    type Error = ApiError;

    fn try_from(event: &StoredEvent) -> Result<Self, ApiError> {
        let data = RawValue::from_string(event.data().to_string()).map_err(|error| {
            tracing::error!(seq = event.seq().value(), %error, "a stored event isn't JSON");
            ApiError::new(
                ErrorCode::Internal,
                format!("event {} is unreadable", event.seq().value()),
            )
        })?;

        Ok(Self {
            seq: event.seq().value(),
            kind: event.kind().name(),
            at: wire_time(event.at()),
            data,
        })
    }
}

#[derive(Serialize)]
pub struct EventsOut {
    events: Vec<EventOut>,
    next_after: u64,
    log_id: String,
}

impl TryFrom<LogPage> for EventsOut {
    type Error = ApiError;

    fn try_from(page: LogPage) -> Result<Self, ApiError> {
        let events = page.events.iter().map(EventOut::try_from).collect::<Result<_, _>>()?;

        Ok(Self {
            events,
            next_after: page.next_after.value(),
            log_id: page.log_id.value().to_string(),
        })
    }
}

#[derive(Serialize)]
pub struct OrderPublishedOut {
    order: OrderOut,
    audience: Vec<String>,
}

impl OrderPublishedOut {
    pub fn new(order: &Order, at: OffsetDateTime) -> Self {
        Self {
            order: OrderOut::new(order, at),
            audience: order
                .offers()
                .iter()
                .map(|offer| offer.finder().as_str().to_string())
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct OrderEndedOut {
    order_id: String,
    state: &'static str,
    ended_at: Option<String>,
    summary: SummaryOut,
}

impl OrderEndedOut {
    pub fn new(order: &Order, at: OffsetDateTime) -> Self {
        Self {
            order_id: order.id().value().to_string(),
            state: order.state(at).name(),
            ended_at: order.ended_at(at).map(wire_time),
            summary: SummaryOut::from(order.summary(at)),
        }
    }
}

#[derive(Serialize)]
pub struct SlotsReservedOut {
    order_id: String,
    finder: String,
    reservation: String,
    numbers: Vec<u64>,
}

impl From<&Reservation> for SlotsReservedOut {
    fn from(reservation: &Reservation) -> Self {
        Self {
            order_id: reservation.order_id().value().to_string(),
            finder: reservation.finder().as_str().to_string(),
            reservation: reservation.id().value().to_string(),
            numbers: reservation.numbers().iter().map(|n| n.value()).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct SlotReleasedOut {
    order_id: String,
    n: u64,
    finder: String,
}

impl From<&Slot> for SlotReleasedOut {
    fn from(slot: &Slot) -> Self {
        Self {
            order_id: slot.order_id().value().to_string(),
            n: slot.n().value(),
            finder: slot.holder().as_str().to_string(),
        }
    }
}

#[derive(Serialize)]
pub struct FindingPostedOut {
    order_id: String,
    n: u64,
    finder: String,
    seeker: String,
    series: Option<String>,
    envelope: Option<EnvelopeOut>,
    files: Vec<FileOut>,
}

impl FindingPostedOut {
    pub fn new(slot: &Slot, seeker: &ClientId, series: Option<ScheduleId>) -> Self {
        Self {
            order_id: slot.order_id().value().to_string(),
            n: slot.n().value(),
            finder: slot.holder().as_str().to_string(),
            seeker: seeker.as_str().to_string(),
            series: series.map(|series| series.value().to_string()),
            envelope: slot.envelope().map(EnvelopeOut::from),
            files: slot.files().iter().map(FileOut::from).collect(),
        }
    }
}
