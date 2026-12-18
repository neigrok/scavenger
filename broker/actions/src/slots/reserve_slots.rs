use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, Reservation, ReservationId, ReserveError, Reserved};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct ReserveSlots<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum ReserveSlotsError {
    #[error(transparent)]
    Reserve(#[from] ReserveError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> ReserveSlots<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        id: ReservationId,
        count: u32,
    ) -> Result<AsOf<Reserved>, ReserveSlotsError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let existing = turn.reservations().find(id).await?;
        let order = turn.orders().find(order_id).await?;
        let reserved =
            Reservation::reserve(existing, order, id, order_id, counterparty, count, now)?;

        let (reserved, batch) = reserved.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(reserved, events_seq, now))
    }
}
