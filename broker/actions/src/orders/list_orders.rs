use broker_domain::order::Order;

use crate::repositories::{Listed, OrderFilter, Page};
use crate::store::{AsOf, Store, StoreError};

pub struct ListOrders<'a> {
    store: &'a dyn Store,
}

impl<'a> ListOrders<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        filter: &OrderFilter,
        page: Page,
    ) -> Result<AsOf<Listed<Order>>, StoreError> {
        let snapshot = self.store.read().await?;

        let orders = snapshot.orders().list(filter, snapshot.now(), page).await?;

        Ok(AsOf::new(orders, snapshot.events_seq(), snapshot.now()))
    }
}
