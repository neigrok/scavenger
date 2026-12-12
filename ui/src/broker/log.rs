use time::OffsetDateTime;

use crate::broker::findings::FindingPosted;
use crate::broker::ids::{ClientId, LogId, OrderId, ScheduleId, Seq};
use crate::broker::orders::{Answer, OrderState};
use crate::broker::schedules::ScheduleState;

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
    FinderRegistered {
        finder: ClientId,
        title: String,
    },
    FinderUnregistered {
        finder: ClientId,
    },
    OrderPublished {
        order: OrderId,
        seeker: ClientId,
        audience: usize,
    },
    OfferAnswered {
        order: OrderId,
        finder: ClientId,
        answer: Answer,
        reason: Option<String>,
    },
    OrderEnded {
        order: OrderId,
        state: OrderState,
    },
    SlotsReserved {
        order: OrderId,
        finder: ClientId,
        numbers: Vec<u64>,
    },
    FindingPosted(FindingPosted),
    SlotReleased {
        order: OrderId,
        n: u64,
        finder: ClientId,
    },
    ScheduleChanged {
        schedule: ScheduleId,
        state: ScheduleState,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventType {
    FinderRegistered,
    FinderUnregistered,
    OrderPublished,
    OfferAnswered,
    OrderEnded,
    SlotsReserved,
    FindingPosted,
    SlotReleased,
    ScheduleChanged,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventFilter {
    event_type: Option<EventType>,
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
            EventKind::FinderRegistered { .. } => EventType::FinderRegistered,
            EventKind::FinderUnregistered { .. } => EventType::FinderUnregistered,
            EventKind::OrderPublished { .. } => EventType::OrderPublished,
            EventKind::OfferAnswered { .. } => EventType::OfferAnswered,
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
            EventKind::FinderRegistered { .. }
            | EventKind::FinderUnregistered { .. }
            | EventKind::OrderPublished { .. }
            | EventKind::OfferAnswered { .. }
            | EventKind::OrderEnded { .. }
            | EventKind::SlotsReserved { .. }
            | EventKind::SlotReleased { .. }
            | EventKind::ScheduleChanged { .. } => None,
        }
    }
}

impl EventType {
    pub fn all() -> [EventType; 9] {
        [
            EventType::FinderRegistered,
            EventType::FinderUnregistered,
            EventType::OrderPublished,
            EventType::OfferAnswered,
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
            EventType::FinderRegistered => "finder.registered",
            EventType::FinderUnregistered => "finder.unregistered",
            EventType::OrderPublished => "order.published",
            EventType::OfferAnswered => "offer.answered",
            EventType::OrderEnded => "order.ended",
            EventType::SlotsReserved => "slots.reserved",
            EventType::FindingPosted => "finding.posted",
            EventType::SlotReleased => "slot.released",
            EventType::ScheduleChanged => "schedule.changed",
        }
    }
}

impl EventFilter {
    pub fn new(event_type: Option<EventType>) -> Self {
        Self { event_type }
    }

    pub fn admits(&self, event: &LoggedEvent) -> bool {
        match (self.event_type, event.kind()) {
            (None, _) => true,
            (Some(event_type), Ok(kind)) => kind.event_type() == event_type,
            (Some(_), Err(_)) => false,
        }
    }

    pub fn event_type(&self) -> Option<EventType> {
        self.event_type
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        let event_type = self.event_type.map(|event_type| ("type", event_type.name().to_string()));

        event_type.into_iter().collect()
    }
}
