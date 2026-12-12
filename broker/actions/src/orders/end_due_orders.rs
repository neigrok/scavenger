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
        let turn = WriteTurn::begin(self.store).await?;

        turn.commit(Batch::new()).await?;

        Ok(())
    }
}
