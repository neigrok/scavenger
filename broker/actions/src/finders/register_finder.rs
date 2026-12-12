use broker_domain::client::ClientId;
use broker_domain::finder::{Finder, Profile, ProfileError};

use crate::finders::finder_with_offers::FinderWithOffers;
use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct RegisterFinder<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum RegisterFinderError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> RegisterFinder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        id: &ClientId,
        profile: Profile,
    ) -> Result<AsOf<FinderWithOffers>, RegisterFinderError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let existing = turn.finders().find(id).await?;
        let active = turn.orders().list_active(now).await?;

        let registered = Finder::register(existing, id.clone(), profile, now)?;
        let (finder, mut batch) = registered.into_parts();

        let mut offered = Vec::new();
        for order in active {
            let (order, offer_batch) = order.offer_to(id, now).into_parts();
            batch.merge(offer_batch);
            offered.push(order);
        }

        let events_seq = turn.commit(batch).await?;

        let registration = FinderWithOffers::new(finder, &offered);
        Ok(AsOf::new(registration, events_seq, now))
    }
}
