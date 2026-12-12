use broker_domain::batch::Batch;

use crate::store::{Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct EndDueOrders<'a> {
    store: &'a dyn Store,
}

impl<'a> EndDueOrders<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self) -> Result<(), StoreError> {
        let due = {
            let snapshot = self.store.read().await?;
            snapshot.orders().list_due(snapshot.now()).await?
        };
        if due.is_empty() {
            return Ok(());
        }

        let turn = WriteTurn::begin(self.store).await?;

        turn.commit(Batch::new()).await?;

        Ok(())
    }
}
