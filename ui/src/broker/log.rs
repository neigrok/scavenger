use time::OffsetDateTime;

use crate::broker::findings::FindingPosted;
use crate::broker::ids::{LogId, Seq};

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
    FindingPosted(FindingPosted),
    Other(String),
    Unreadable { name: String, reason: String },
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
