use broker_domain::client::ClientId;

use crate::store::{Store, StoreError};

pub struct UnregisterFinder<'a> {
    store: &'a dyn Store,
}

impl<'a> UnregisterFinder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: &ClientId) -> Result<(), StoreError> {
        let unit = self.store.write().await?;

        let Some(finder) = unit.finders().find(id).await? else {
            return Ok(());
        };
        let (_, batch) = finder.unregister().into_parts();

        unit.commit(batch).await?;

        Ok(())
    }
}
