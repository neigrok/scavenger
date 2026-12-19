use broker_domain::order::OrderId;
use broker_domain::thread::Thread;

use crate::store::{AsOf, Store, StoreError};

pub struct GetThread<'a> {
    store: &'a dyn Store,
}

impl<'a> GetThread<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    // the whole thread an order is in, from the order at the top of the chain it serves
    pub async fn run(&self, id: OrderId) -> Result<Option<AsOf<Thread>>, StoreError> {
        let snapshot = self.store.read().await?;

        let Some(starter) = snapshot.orders().find_starter(id).await? else {
            return Ok(None);
        };
        let below = snapshot.orders().list_below(&[starter.id()]).await?;

        let thread = Thread::new(starter, below);

        Ok(Some(AsOf::new(
            thread,
            snapshot.events_seq(),
            snapshot.now(),
        )))
    }
}
