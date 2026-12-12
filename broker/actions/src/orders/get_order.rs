use broker_domain::order::{Order, OrderId};

use crate::store::{AsOf, Store, StoreError};

pub struct GetOrder<'a> {
    store: &'a dyn Store,
}

impl<'a> GetOrder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: OrderId) -> Result<Option<AsOf<Order>>, StoreError> {
        let snapshot = self.store.read().await?;

        let order = snapshot.orders().find(id).await?;

        Ok(order.map(|order| AsOf::new(order, snapshot.events_seq(), snapshot.now())))
    }
}
