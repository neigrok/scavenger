use broker_domain::slot::Slot;

use crate::repositories::{FindingFilter, Listed, Page};
use crate::store::{AsOf, Store, StoreError};

pub struct ListFindings<'a> {
    store: &'a dyn Store,
}

impl<'a> ListFindings<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        filter: &FindingFilter,
        page: Page,
    ) -> Result<AsOf<Listed<Slot>>, StoreError> {
        let snapshot = self.store.read().await?;
        let findings = snapshot.slots().list_findings(filter, page).await?;

        Ok(AsOf::new(findings, snapshot.events_seq(), snapshot.now()))
    }
}
