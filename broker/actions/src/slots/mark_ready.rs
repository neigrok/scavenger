use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{Contents, Envelope, Slot, SlotError};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct MarkReady<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum MarkReadyError {
    #[error("order {} has no slot {}", .order_id.value(), .n.value())]
    UnknownSlot { order_id: OrderId, n: SlotNumber },
    #[error(transparent)]
    Refused(#[from] SlotError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> MarkReady<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        n: SlotNumber,
        envelope: Envelope,
        contents: &Contents,
    ) -> Result<AsOf<Slot>, MarkReadyError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let order = turn.orders().find(order_id).await?;
        let slot = turn.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            return Err(MarkReadyError::UnknownSlot { order_id, n });
        };

        let known = turn.slot_files().list_known(counterparty, &contents.fingerprints()).await?;
        let posted_seq = turn.events_seq().next();
        let ready = slot.ready(
            &order,
            counterparty,
            envelope,
            contents,
            &known,
            posted_seq,
            now,
        )?;

        let (ready, batch) = ready.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(ready, events_seq, now))
    }
}
