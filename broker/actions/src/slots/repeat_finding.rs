use broker_domain::blob::Fingerprint;
use broker_domain::client::ClientId;
use broker_domain::event::Seq;
use broker_domain::order::{OrderId, Reservation, ReservationId, ReserveError, Reserved};
use broker_domain::slot::{Slot, SlotError};
use time::OffsetDateTime;

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

// posts a finding its counterparty posted before, by its fingerprint alone: a slot reserved, filled and ready at once
pub struct RepeatFinding<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum RepeatFindingError {
    #[error("no order {}", .0.value())]
    UnknownOrder(OrderId),
    #[error("{} posted no finding with the fingerprint {fingerprint}", .counterparty.as_str())]
    UnknownFingerprint {
        counterparty: ClientId,
        fingerprint: Fingerprint,
    },
    #[error(transparent)]
    Reserve(#[from] ReserveError),
    #[error(transparent)]
    Refused(#[from] SlotError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> RepeatFinding<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        id: ReservationId,
        fingerprint: Fingerprint,
        observed_at: OffsetDateTime,
    ) -> Result<AsOf<Slot>, RepeatFindingError> {
        let turn = WriteTurn::begin(self.store).await?;
        let now = turn.now();

        let Some(order) = turn.orders().find(order_id).await? else {
            return Err(RepeatFindingError::UnknownOrder(order_id));
        };
        let Some(earlier) = turn.slots().find_known(counterparty, &fingerprint).await? else {
            return Err(RepeatFindingError::UnknownFingerprint {
                counterparty: counterparty.clone(),
                fingerprint,
            });
        };

        let existing = turn.reservations().find(id).await?;
        let reserved = Reservation::reserve(
            existing,
            Some(order.clone()),
            id,
            order_id,
            counterparty,
            1,
            now,
        )?;
        let (reserved, mut batch) = reserved.into_parts();

        let slot = match &reserved {
            Reserved::New(reservation) => Slot::new(
                order_id,
                reservation.first(),
                counterparty.clone(),
                id,
                now,
                None,
                Vec::new(),
            ),
            Reserved::Repeat(reservation) => {
                let Some(slot) = turn.slots().find(order_id, reservation.first()).await? else {
                    unreachable!("a reservation's slots are never deleted");
                };

                slot
            }
        };

        let posted_seq = Seq::new(turn.events_seq().value() + batch.events().len() as u64).next();
        let repeated = slot.repeat(&order, counterparty, &earlier, observed_at, posted_seq, now)?;
        let (ready, posted) = repeated.into_parts();
        batch.merge(posted);
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(ready, events_seq, now))
    }
}
