use broker_domain::client::ClientId;
use broker_domain::finder::Finder;

use crate::store::{AsOf, Store, StoreError};

pub struct GetFinder<'a> {
    store: &'a dyn Store,
}

impl<'a> GetFinder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: &ClientId) -> Result<Option<AsOf<Finder>>, StoreError> {
        let snapshot = self.store.read().await?;

        let finder = snapshot.finders().find(id).await?;

        Ok(finder.map(|finder| AsOf::new(finder, snapshot.events_seq(), snapshot.now())))
    }
}
