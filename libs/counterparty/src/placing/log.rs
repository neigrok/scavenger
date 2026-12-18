use time::OffsetDateTime;

use crate::placing::counterparties::Counterparty;
use crate::placing::findings::FindingPosted;
use crate::placing::ids::{ClientId, LogId, OrderId, ScheduleId, Seq};
use crate::placing::orders::{Answer, OrderState};
use crate::placing::schedules::ScheduleState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    after: Seq,
    log_id: LogId,
}

impl Cursor {
    pub fn new(after: Seq, log_id: LogId) -> Self {
        Self { after, log_id }
    }

    pub fn after(&self) -> Seq {
        self.after
    }

    pub fn log_id(&self) -> &LogId {
        &self.log_id
    }
}

#[derive(Debug)]
pub struct EventPage {
    events: Vec<LoggedEvent>,
    cursor: Cursor,
}

impl EventPage {
    pub fn new(events: Vec<LoggedEvent>, cursor: Cursor) -> Self {
        Self { events, cursor }
    }

    pub fn events(&self) -> &[LoggedEvent] {
        &self.events
    }

    pub fn into_parts(self) -> (Vec<LoggedEvent>, Cursor) {
        (self.events, self.cursor)
    }
}

#[derive(Clone, Debug)]
pub struct LoggedEvent {
    seq: Seq,
    at: OffsetDateTime,
    kind: Result<EventKind, UnreadableEvent>,
}

#[derive(Clone, Debug)]
pub struct UnreadableEvent {
    name: String,
    reason: String,
}

#[derive(Clone, Debug)]
pub enum EventKind {
    CounterpartyRegistered(Counterparty),
    CounterpartyUnregistered(Counterparty),
    OrderPublished {
        order: OrderId,
        owner: ClientId,
        audience: usize,
    },
    OfferAnswered {
        order: OrderId,
        counterparty: ClientId,
        answer: Answer,
        reason: Option<String>,
    },
    OfferLooked {
        order: OrderId,
        counterparty: ClientId,
        // what the look keeps missing, when it can't get through
        missed: Option<String>,
    },
    OrderEnded {
        order: OrderId,
        state: OrderState,
    },
    SlotsReserved {
        order: OrderId,
        counterparty: ClientId,
        numbers: Vec<u64>,
    },
    FindingPosted(FindingPosted),
    SlotReleased {
        order: OrderId,
        n: u64,
        counterparty: ClientId,
    },
    ScheduleChanged {
        schedule: ScheduleId,
        state: ScheduleState,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventType {
    CounterpartyRegistered,
    CounterpartyUnregistered,
    OrderPublished,
    OfferAnswered,
    OfferLooked,
    OrderEnded,
    SlotsReserved,
    FindingPosted,
    SlotReleased,
    ScheduleChanged,
}

impl LoggedEvent {
    pub fn new(seq: Seq, at: OffsetDateTime, kind: EventKind) -> Self {
        Self {
            seq,
            at,
            kind: Ok(kind),
        }
    }

    pub fn unreadable(seq: Seq, at: OffsetDateTime, unreadable: UnreadableEvent) -> Self {
        Self {
            seq,
            at,
            kind: Err(unreadable),
        }
    }

    pub fn seq(&self) -> Seq {
        self.seq
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }

    pub fn kind(&self) -> Result<&EventKind, &UnreadableEvent> {
        self.kind.as_ref()
    }

    pub fn type_name(&self) -> &str {
        match &self.kind {
            Ok(kind) => kind.event_type().name(),
            Err(unreadable) => &unreadable.name,
        }
    }
}

impl UnreadableEvent {
    pub fn new(name: String, reason: String) -> Self {
        Self { name, reason }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl EventKind {
    pub fn event_type(&self) -> EventType {
        match self {
            EventKind::CounterpartyRegistered(_) => EventType::CounterpartyRegistered,
            EventKind::CounterpartyUnregistered(_) => EventType::CounterpartyUnregistered,
            EventKind::OrderPublished { .. } => EventType::OrderPublished,
            EventKind::OfferAnswered { .. } => EventType::OfferAnswered,
            EventKind::OfferLooked { .. } => EventType::OfferLooked,
            EventKind::OrderEnded { .. } => EventType::OrderEnded,
            EventKind::SlotsReserved { .. } => EventType::SlotsReserved,
            EventKind::FindingPosted(_) => EventType::FindingPosted,
            EventKind::SlotReleased { .. } => EventType::SlotReleased,
            EventKind::ScheduleChanged { .. } => EventType::ScheduleChanged,
        }
    }

    pub fn finding_posted(&self) -> Option<&FindingPosted> {
        match self {
            EventKind::FindingPosted(posted) => Some(posted),
            EventKind::CounterpartyRegistered(_)
            | EventKind::CounterpartyUnregistered(_)
            | EventKind::OrderPublished { .. }
            | EventKind::OfferAnswered { .. }
            | EventKind::OfferLooked { .. }
            | EventKind::OrderEnded { .. }
            | EventKind::SlotsReserved { .. }
            | EventKind::SlotReleased { .. }
            | EventKind::ScheduleChanged { .. } => None,
        }
    }
}

impl EventType {
    pub fn all() -> [EventType; 10] {
        [
            EventType::CounterpartyRegistered,
            EventType::CounterpartyUnregistered,
            EventType::OrderPublished,
            EventType::OfferAnswered,
            EventType::OfferLooked,
            EventType::OrderEnded,
            EventType::SlotsReserved,
            EventType::FindingPosted,
            EventType::SlotReleased,
            EventType::ScheduleChanged,
        ]
    }

    pub fn parsed(name: &str) -> Option<EventType> {
        Self::all().into_iter().find(|event_type| event_type.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            EventType::CounterpartyRegistered => "counterparty.registered",
            EventType::CounterpartyUnregistered => "counterparty.unregistered",
            EventType::OrderPublished => "order.published",
            EventType::OfferAnswered => "offer.answered",
            EventType::OfferLooked => "offer.looked",
            EventType::OrderEnded => "order.ended",
            EventType::SlotsReserved => "slots.reserved",
            EventType::FindingPosted => "finding.posted",
            EventType::SlotReleased => "slot.released",
            EventType::ScheduleChanged => "schedule.changed",
        }
    }
}
