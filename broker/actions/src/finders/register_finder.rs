use broker_domain::client::ClientId;
use broker_domain::finder::{Finder, Profile, ProfileError};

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
    ) -> Result<AsOf<Finder>, RegisterFinderError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let existing = turn.finders().find(id).await?;
        let registered = Finder::register(existing, id.clone(), profile, now)?;

        let (finder, batch) = registered.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(finder, events_seq, now))
    }
}
