use uuid::Uuid;

use crate::finder::Finder;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seq(u64);

impl Seq {
    pub fn new(seq: u64) -> Self {
        Self(seq)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogId(Uuid);

impl LogId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    FinderRegistered(Finder),
    FinderUnregistered(Finder),
}

impl Event {
    pub fn kind(&self) -> EventKind {
        match self {
            Event::FinderRegistered(_) => EventKind::FinderRegistered,
            Event::FinderUnregistered(_) => EventKind::FinderUnregistered,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    FinderRegistered,
    FinderUnregistered,
}

impl EventKind {
    pub fn all() -> [EventKind; 2] {
        [EventKind::FinderRegistered, EventKind::FinderUnregistered]
    }

    pub fn name(self) -> &'static str {
        match self {
            EventKind::FinderRegistered => "finder.registered",
            EventKind::FinderUnregistered => "finder.unregistered",
        }
    }

    pub fn from_name(name: &str) -> Option<EventKind> {
        Self::all().into_iter().find(|kind| kind.name() == name)
    }
}
