use broker_domain::client::ClientId;

use crate::finders::finder_with_offers::FinderWithOffers;
use crate::store::{AsOf, Store, StoreError};

pub struct GetFinder<'a> {
    store: &'a dyn Store,
}

impl<'a> GetFinder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: &ClientId) -> Result<Option<AsOf<FinderWithOffers>>, StoreError> {
        let snapshot = self.store.read().await?;

        let Some(finder) = snapshot.finders().find(id).await? else {
            return Ok(None);
        };
        let active = snapshot.orders().list_active(snapshot.now()).await?;

        let found = FinderWithOffers::new(finder, &active);
        Ok(Some(AsOf::new(
            found,
            snapshot.events_seq(),
            snapshot.now(),
        )))
    }
}
