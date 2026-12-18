use broker_domain::client::ClientId;

use crate::store::{Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct UnregisterCounterparty<'a> {
    store: &'a dyn Store,
}

impl<'a> UnregisterCounterparty<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: &ClientId) -> Result<(), StoreError> {
        let turn = WriteTurn::begin(self.store).await?;

        let Some(counterparty) = turn.counterparties().find(id).await? else {
            return Ok(());
        };
        let (_, batch) = counterparty.unregister().into_parts();

        turn.commit(batch).await?;

        Ok(())
    }
}
