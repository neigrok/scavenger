use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::taking::broker::{Order, OrderId};

// an order the counterparty answered yes, and the query it looks for on it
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

// the orders the desk is seeing through, for whoever else in the counterparty asks: none once it waits to be answered, or the
// order once it is answered yes
pub struct OpenOrders<Q> {
    orders: Mutex<BTreeMap<OrderId, Option<Arc<OpenOrder<Q>>>>>,
}

impl<Q> Default for OpenOrders<Q> {
    fn default() -> Self {
        Self {
            orders: Mutex::new(BTreeMap::new()),
        }
    }
}

impl<Q> OpenOrders<Q> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn offer(&self, order: OrderId) {
        self.orders().insert(order, None);
    }

    pub fn open(&self, open: OpenOrder<Q>) -> Arc<OpenOrder<Q>> {
        let open = Arc::new(open);

        self.orders().insert(open.id(), Some(Arc::clone(&open)));

        open
    }

    pub fn end(&self, order: OrderId) {
        self.orders().remove(&order);
    }

    pub fn holds(&self, order: OrderId) -> bool {
        self.orders().contains_key(&order)
    }

    pub fn all(&self) -> Vec<Arc<OpenOrder<Q>>> {
        self.orders().values().flatten().cloned().collect()
    }

    pub fn waiting(&self) -> usize {
        self.orders().values().filter(|open| open.is_none()).count()
    }

    // every change is one statement, so one who panicked holding the orders left them whole
    fn orders(&self) -> MutexGuard<'_, BTreeMap<OrderId, Option<Arc<OpenOrder<Q>>>>> {
        self.orders.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
