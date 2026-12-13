use std::collections::BTreeMap;

use time::OffsetDateTime;

use crate::broker::{Order, OrderId};

// an order the finder answered yes, and the query it looks for on it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenOrder<Q> {
    order: Order,
    query: Q,
}

impl<Q> OpenOrder<Q> {
    pub fn new(order: Order, query: Q) -> Self {
        Self { order, query }
    }

    pub fn id(&self) -> OrderId {
        self.order.id()
    }

    pub fn order(&self) -> &Order {
        &self.order
    }

    pub fn query(&self) -> &Q {
        &self.query
    }
}

// an order offered that the finder couldn't take yet: the broker didn't give its terms, or it couldn't be
// answered
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waiting {
    Unread(OrderId),
    Unanswered(Order),
}

impl Waiting {
    pub fn id(&self) -> OrderId {
        match self {
            Waiting::Unread(order) => *order,
            Waiting::Unanswered(order) => order.id(),
        }
    }
}

// the orders a finder works on: those it answered yes, and those it couldn't take yet. An order answered no
// is neither: it is done with
pub struct OpenOrders<Q> {
    open: BTreeMap<OrderId, OpenOrder<Q>>,
    waiting: BTreeMap<OrderId, Waiting>,
}

impl<Q> Default for OpenOrders<Q> {
    fn default() -> Self {
        Self {
            open: BTreeMap::new(),
            waiting: BTreeMap::new(),
        }
    }
}

impl<Q> OpenOrders<Q> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, order: Order, query: Q) {
        self.waiting.remove(&order.id());
        self.open.insert(order.id(), OpenOrder::new(order, query));
    }

    pub fn wait(&mut self, waiting: Waiting) {
        self.waiting.insert(waiting.id(), waiting);
    }

    pub fn end(&mut self, order: OrderId) {
        self.open.remove(&order);
        self.waiting.remove(&order);
    }

    // what waits is handed back to be tried again, but for the orders that ended meanwhile
    pub fn take_waiting(&mut self, now: OffsetDateTime) -> Vec<Waiting> {
        std::mem::take(&mut self.waiting)
            .into_values()
            .filter(|waiting| match waiting {
                Waiting::Unread(_) => true,
                Waiting::Unanswered(order) => order.active_until() > now,
            })
            .collect()
    }

    // the orders held here that the broker no longer offers: they ended while the finder wasn't listening
    pub fn withdrawn(&self, offers: &[OrderId]) -> Vec<OrderId> {
        self.open
            .keys()
            .chain(self.waiting.keys())
            .filter(|order| !offers.contains(order))
            .copied()
            .collect()
    }

    // the offers not held here: new, or answered no before, which the kept answer settles again
    pub fn untaken(&self, offers: &[OrderId]) -> Vec<OrderId> {
        offers
            .iter()
            .filter(|order| !self.open.contains_key(order) && !self.waiting.contains_key(order))
            .copied()
            .collect()
    }

    pub fn get(&self, order: OrderId) -> Option<&OpenOrder<Q>> {
        self.open.get(&order)
    }

    pub fn all(&self) -> impl Iterator<Item = &OpenOrder<Q>> {
        self.open.values()
    }

    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    pub fn waiting_len(&self) -> usize {
        self.waiting.len()
    }
}
