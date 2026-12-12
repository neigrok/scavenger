use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::Slot;

use crate::store::{AsOf, Store, StoreError};

pub struct GetSlot<'a> {
    store: &'a dyn Store,
}

impl<'a> GetSlot<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        order_id: OrderId,
        n: SlotNumber,
    ) -> Result<Option<AsOf<Slot>>, StoreError> {
        let snapshot = self.store.read().await?;
        let now = snapshot.now();

        let order = snapshot.orders().find(order_id).await?;
        let slot = snapshot.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            return Ok(None);
        };

        let judged = slot.judged(&order, now);
        Ok(Some(AsOf::new(judged, snapshot.events_seq(), now)))
    }
}
