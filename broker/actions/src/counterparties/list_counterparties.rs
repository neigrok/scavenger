use broker_domain::counterparty::{Counterparty, CounterpartyState};

use crate::repositories::{Listed, Page};
use crate::store::{AsOf, Store, StoreError};

pub struct ListCounterparties<'a> {
    store: &'a dyn Store,
}

impl<'a> ListCounterparties<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        state: Option<CounterpartyState>,
        page: Page,
    ) -> Result<AsOf<Listed<Counterparty>>, StoreError> {
        let snapshot = self.store.read().await?;

        let counterparties = snapshot.counterparties().list(state, page).await?;

        Ok(AsOf::new(
            counterparties,
            snapshot.events_seq(),
            snapshot.now(),
        ))
    }
}
