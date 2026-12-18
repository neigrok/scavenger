use broker_domain::client::ClientId;

use crate::counterparties::counterparty_with_offers::CounterpartyWithOffers;
use crate::store::{AsOf, Store, StoreError};

pub struct GetCounterparty<'a> {
    store: &'a dyn Store,
}

impl<'a> GetCounterparty<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        id: &ClientId,
    ) -> Result<Option<AsOf<CounterpartyWithOffers>>, StoreError> {
        let snapshot = self.store.read().await?;

        let Some(counterparty) = snapshot.counterparties().find(id).await? else {
            return Ok(None);
        };
        let active = snapshot.orders().list_active(snapshot.now()).await?;

        let found = CounterpartyWithOffers::new(counterparty, &active);
        Ok(Some(AsOf::new(
            found,
            snapshot.events_seq(),
            snapshot.now(),
        )))
    }
}
