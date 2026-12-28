use sqlx::SqlitePool;
use sqlx::sqlite::SqliteQueryResult;

use crate::domain::batch::{Batch, Write};
use crate::store::database::StoreError;
use crate::store::items::ItemStore;
use crate::store::orders::OrderStore;

pub struct BatchStore {
    pool: SqlitePool,
}

#[derive(Debug, thiserror::Error)]
pub enum CommitError {
    // another scout wrote first: whoever decided on what it read decides again
    #[error("another scout wrote at the same time")]
    Outdated,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<sqlx::Error> for CommitError {
    fn from(error: sqlx::Error) -> Self {
        // a number given to something else in the meantime
        let is_taken = error.as_database_error().is_some_and(|error| error.is_unique_violation());

        if is_taken {
            CommitError::Outdated
        } else {
            CommitError::Store(StoreError::Database(error))
        }
    }
}

impl CommitError {
    pub fn refuse_outdated(updated: &SqliteQueryResult) -> Result<(), CommitError> {
        match updated.rows_affected() {
            0 => Err(CommitError::Outdated),
            _ => Ok(()),
        }
    }
}

impl BatchStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        for write in batch.writes() {
            match write {
                Write::NewOrder(order) => OrderStore::insert(&mut transaction, order).await?,
                Write::ChangedOrder(order) => OrderStore::update(&mut transaction, order).await?,
                Write::NewItem(item) => ItemStore::insert(&mut transaction, item).await?,
                Write::ChangedItem(item) => ItemStore::update(&mut transaction, item).await?,
                Write::NewTelling { item, told } => {
                    ItemStore::insert_telling(&mut transaction, *item, told).await?;
                }
                Write::OrderItem { order, item } => {
                    ItemStore::insert_into_order(&mut transaction, *order, *item).await?;
                }
            }
        }

        transaction.commit().await?;
        Ok(())
    }
}
