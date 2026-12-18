use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{Slot, SlotError};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct ReleaseSlot<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum ReleaseSlotError {
    #[error("order {} has no slot {}", .order_id.value(), .n.value())]
    UnknownSlot { order_id: OrderId, n: SlotNumber },
    #[error(transparent)]
    Refused(#[from] SlotError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> ReleaseSlot<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        n: SlotNumber,
    ) -> Result<AsOf<Slot>, ReleaseSlotError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let order = turn.orders().find(order_id).await?;
        let slot = turn.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            return Err(ReleaseSlotError::UnknownSlot { order_id, n });
        };

        let (released, batch) = slot.release(&order, counterparty, now)?.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(released, events_seq, now))
    }
}
