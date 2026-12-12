use std::sync::Arc;

use broker_actions::store::StoreError;
use sqlx::{Postgres, Transaction};
use tokio::sync::{Mutex, OwnedMappedMutexGuard, OwnedMutexGuard};

#[derive(Clone)]
pub struct PgTransaction(Arc<Mutex<Option<Transaction<'static, Postgres>>>>);

impl PgTransaction {
    pub fn new(transaction: Transaction<'static, Postgres>) -> Self {
        Self(Arc::new(Mutex::new(Some(transaction))))
    }

    pub async fn lock(
        &self,
    ) -> Result<
        OwnedMappedMutexGuard<
            Option<Transaction<'static, Postgres>>,
            Transaction<'static, Postgres>,
        >,
        StoreError,
    > {
        let guard = self.0.clone().lock_owned().await;

        OwnedMutexGuard::try_map(guard, Option::as_mut)
            .map_err(|_| StoreError::Database("the transaction has already been committed".into()))
    }

    pub async fn commit(&self) -> Result<(), StoreError> {
        let Some(transaction) = self.0.lock().await.take() else {
            return Err(StoreError::Database(
                "the transaction has already been committed".into(),
            ));
        };

        transaction.commit().await.map_err(|error| StoreError::Database(error.into()))
    }
}
