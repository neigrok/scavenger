use time::OffsetDateTime;

use crate::blob::{Blob, BlobId};
use crate::counterparty::Counterparty;
use crate::event::Event;
use crate::order::{Offer, Order, OrderId, Reservation};
use crate::schedule::Schedule;
use crate::slot::{FileKey, Slot, SlotFile};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    NewCounterparty(Counterparty),
    ChangedCounterparty(Counterparty),
    NewOrder(Order),
    ChangedOrder(Order),
    NewOffer(Offer),
    ChangedOffer(Offer),
    NewReservation(Reservation),
    OpenSlotsExpired {
        order_id: OrderId,
        at: OffsetDateTime,
    },
    ChangedSlot(Slot),
    NewBlob(Blob),
    NewSlotFile(SlotFile),
    DiscardedFile {
        key: FileKey,
        at: OffsetDateTime,
    },
    DeletedBlob(BlobId),
    NewSchedule(Schedule),
    ChangedSchedule(Schedule),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    writes: Vec<Write>,
    events: Vec<Event>,
}

impl Batch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn write(&mut self, write: Write) {
        self.writes.push(write);
    }

    pub fn record(&mut self, event: Event) {
        self.events.push(event);
    }

    pub fn merge(&mut self, other: Batch) {
        self.writes.extend(other.writes);
        self.events.extend(other.events);
    }

    pub fn writes(&self) -> &[Write] {
        &self.writes
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome<T> {
    value: T,
    batch: Batch,
}

impl<T> Outcome<T> {
    pub fn new(value: T, batch: Batch) -> Self {
        Self { value, batch }
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn batch(&self) -> &Batch {
        &self.batch
    }

    pub fn into_parts(self) -> (T, Batch) {
        (self.value, self.batch)
    }
}
