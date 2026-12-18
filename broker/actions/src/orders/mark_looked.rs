use broker_domain::client::ClientId;
use broker_domain::order::{LookedError, Order, OrderId, Reason};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct MarkLooked<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum MarkLookedError {
    #[error("no order {}", .0.value())]
    NotFound(OrderId),
    #[error(transparent)]
    Looked(#[from] LookedError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> MarkLooked<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        missed: Option<Reason>,
    ) -> Result<AsOf<Order>, MarkLookedError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let Some(order) = turn.orders().find(order_id).await? else {
            return Err(MarkLookedError::NotFound(order_id));
        };

        let (order, batch) = order.mark_looked(counterparty, missed, now)?.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(order, events_seq, now))
    }
}
