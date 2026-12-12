use broker_domain::client::ClientId;
use broker_domain::finder::{Finder, Profile};

use crate::store::{AsOf, Store, StoreError};

pub struct RegisterFinder<'a> {
    store: &'a dyn Store,
}

impl<'a> RegisterFinder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: &ClientId, profile: Profile) -> Result<AsOf<Finder>, StoreError> {
        let unit = self.store.write().await?;

        let existing = unit.finders().find(id).await?;
        let registered = Finder::register(existing, id.clone(), profile, unit.now());

        let (finder, batch) = registered.into_parts();
        let events_seq = unit.commit(batch).await?;

        Ok(AsOf::new(finder, events_seq))
    }
}
