use uuid::Uuid;

use crate::client::ClientId;
use crate::finder::Finder;
use crate::order::{Offer, Order, Reservation};
use crate::schedule::{Schedule, ScheduleId};
use crate::slot::Slot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seq(u64);

impl Seq {
    pub fn new(seq: u64) -> Self {
        Self(seq)
    }

    pub fn value(self) -> u64 {
        self.0
    }

    pub fn next(self) -> Seq {
        Seq(self.0 + 1)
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
    OrderPublished(Order),
    OfferAnswered(Offer),
    OrderEnded(Order),
    SlotsReserved(Reservation),
    FindingPosted {
        slot: Slot,
        seeker: ClientId,
        series: Option<ScheduleId>,
    },
    SlotReleased(Slot),
    ScheduleChanged(Schedule),
}

impl Event {
    pub fn kind(&self) -> EventKind {
        match self {
            Event::FinderRegistered(_) => EventKind::FinderRegistered,
            Event::FinderUnregistered(_) => EventKind::FinderUnregistered,
            Event::OrderPublished(_) => EventKind::OrderPublished,
            Event::OfferAnswered(_) => EventKind::OfferAnswered,
            Event::OrderEnded(_) => EventKind::OrderEnded,
            Event::SlotsReserved(_) => EventKind::SlotsReserved,
            Event::FindingPosted { .. } => EventKind::FindingPosted,
            Event::SlotReleased(_) => EventKind::SlotReleased,
            Event::ScheduleChanged(_) => EventKind::ScheduleChanged,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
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

impl EventKind {
    pub fn all() -> [EventKind; 9] {
        [
            EventKind::FinderRegistered,
            EventKind::FinderUnregistered,
            EventKind::OrderPublished,
            EventKind::OfferAnswered,
            EventKind::OrderEnded,
            EventKind::SlotsReserved,
            EventKind::FindingPosted,
            EventKind::SlotReleased,
            EventKind::ScheduleChanged,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            EventKind::FinderRegistered => "finder.registered",
            EventKind::FinderUnregistered => "finder.unregistered",
            EventKind::OrderPublished => "order.published",
            EventKind::OfferAnswered => "offer.answered",
            EventKind::OrderEnded => "order.ended",
            EventKind::SlotsReserved => "slots.reserved",
            EventKind::FindingPosted => "finding.posted",
            EventKind::SlotReleased => "slot.released",
            EventKind::ScheduleChanged => "schedule.changed",
        }
    }

    pub fn from_name(name: &str) -> Option<EventKind> {
        Self::all().into_iter().find(|kind| kind.name() == name)
    }
}
