use crate::domain::item::{Item, Telling};
use crate::domain::numbers::{ItemNumber, OrderNumber};
use crate::domain::order::Order;

#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    NewOrder(Order),
    ChangedOrder(Order),
    NewItem(Item),
    ChangedItem(Item),
    NewTelling {
        item: ItemNumber,
        told: Telling,
    },
    OrderItem {
        order: OrderNumber,
        item: ItemNumber,
    },
}

// what a command changes, kept all at once or not at all
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    writes: Vec<Write>,
}

impl Batch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn write(&mut self, write: Write) {
        self.writes.push(write);
    }

    pub fn merge(&mut self, other: Batch) {
        self.writes.extend(other.writes);
    }

    pub fn writes(&self) -> &[Write] {
        &self.writes
    }
}
