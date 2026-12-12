use broker_domain::finder::{Finder, FinderState};

use crate::repositories::{Listed, Page};
use crate::store::{AsOf, Store, StoreError};

pub struct ListFinders<'a> {
    store: &'a dyn Store,
}

impl<'a> ListFinders<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        state: Option<FinderState>,
        page: Page,
    ) -> Result<AsOf<Listed<Finder>>, StoreError> {
        let snapshot = self.store.read().await?;

        let finders = snapshot.finders().list(state, page).await?;

        Ok(AsOf::new(finders, snapshot.events_seq(), snapshot.now()))
    }
}
