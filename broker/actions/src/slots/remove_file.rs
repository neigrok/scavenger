use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::SlotError;

use crate::store::{Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct RemoveFile<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum RemoveFileError {
    #[error("order {} has no slot {}", .order_id.value(), .n.value())]
    UnknownSlot { order_id: OrderId, n: SlotNumber },
    #[error(transparent)]
    Refused(#[from] SlotError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> RemoveFile<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        n: SlotNumber,
        name: &str,
    ) -> Result<(), RemoveFileError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let order = turn.orders().find(order_id).await?;
        let slot = turn.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            return Err(RemoveFileError::UnknownSlot { order_id, n });
        };

        let (_, batch) = slot.remove_file(&order, counterparty, name, now)?.into_parts();
        turn.commit(batch).await?;

        Ok(())
    }
}
