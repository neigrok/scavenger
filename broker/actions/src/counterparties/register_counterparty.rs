use broker_domain::client::ClientId;
use broker_domain::counterparty::{Counterparty, Profile, ProfileError};

use crate::counterparties::counterparty_with_offers::CounterpartyWithOffers;
use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct RegisterCounterparty<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum RegisterCounterpartyError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> RegisterCounterparty<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        id: &ClientId,
        profile: Profile,
    ) -> Result<AsOf<CounterpartyWithOffers>, RegisterCounterpartyError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let existing = turn.counterparties().find(id).await?;
        let active = turn.orders().list_active(now).await?;

        let registered = Counterparty::register(existing, id.clone(), profile, now)?;
        let (counterparty, mut batch) = registered.into_parts();

        let mut offered = Vec::new();
        for order in active {
            let (order, offer_batch) = order.offer_to(id, now).into_parts();
            batch.merge(offer_batch);
            offered.push(order);
        }

        let events_seq = turn.commit(batch).await?;

        let registration = CounterpartyWithOffers::new(counterparty, &offered);
        Ok(AsOf::new(registration, events_seq, now))
    }
}
