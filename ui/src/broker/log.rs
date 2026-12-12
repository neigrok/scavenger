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
    kind: EventKind,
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
    Unreadable {
        name: String,
        reason: String,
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

pub struct LogStretch {
    events: Vec<LoggedEvent>,
    after: Seq,
    upto: Seq,
    end: Cursor,
}

impl LoggedEvent {
    pub fn new(seq: Seq, at: OffsetDateTime, kind: EventKind) -> Self {
        Self { seq, at, kind }
    }

    pub fn seq(&self) -> Seq {
        self.seq
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }

    pub fn kind(&self) -> &EventKind {
        &self.kind
    }
}

impl EventKind {
    pub fn type_name(&self) -> &str {
        match self {
            EventKind::FinderRegistered { .. } => EventType::FinderRegistered.name(),
            EventKind::FinderUnregistered { .. } => EventType::FinderUnregistered.name(),
            EventKind::OrderPublished { .. } => EventType::OrderPublished.name(),
            EventKind::OfferAnswered { .. } => EventType::OfferAnswered.name(),
            EventKind::OrderEnded { .. } => EventType::OrderEnded.name(),
            EventKind::SlotsReserved { .. } => EventType::SlotsReserved.name(),
            EventKind::FindingPosted(_) => EventType::FindingPosted.name(),
            EventKind::SlotReleased { .. } => EventType::SlotReleased.name(),
            EventKind::ScheduleChanged { .. } => EventType::ScheduleChanged.name(),
            EventKind::Unreadable { name, .. } => name,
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
        match self.event_type {
            Some(event_type) => event.kind().type_name() == event_type.name(),
            None => true,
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

impl LogStretch {
    pub fn new(events: Vec<LoggedEvent>, after: Seq, upto: Seq, end: Cursor) -> Self {
        Self {
            events,
            after,
            upto,
            end,
        }
    }

    pub fn events(&self) -> &[LoggedEvent] {
        &self.events
    }

    pub fn after(&self) -> Seq {
        self.after
    }

    pub fn upto(&self) -> Seq {
        self.upto
    }

    pub fn end(&self) -> &Cursor {
        &self.end
    }

    pub fn is_latest(&self) -> bool {
        self.upto == self.end.after()
    }

    pub fn earlier(&self) -> Option<Seq> {
        (self.after.value() > 0).then_some(self.after)
    }
}
