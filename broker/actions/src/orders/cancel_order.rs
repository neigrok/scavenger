use broker_domain::client::ClientId;
use broker_domain::order::{CancelError, Order, OrderId};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct CancelOrder<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum CancelOrderError {
    #[error("no order {}", .0.value())]
    NotFound(OrderId),
    #[error(transparent)]
    Cancel(#[from] CancelError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> CancelOrder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        seeker: &ClientId,
        id: OrderId,
    ) -> Result<AsOf<Order>, CancelOrderError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let Some(order) = turn.orders().find(id).await? else {
            return Err(CancelOrderError::NotFound(id));
        };
        let cancelled = order.cancel(seeker, now)?;

        let (order, batch) = cancelled.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(order, events_seq, now))
    }
}
