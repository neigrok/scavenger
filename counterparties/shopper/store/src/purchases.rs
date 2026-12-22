use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, PurchaseRepository, StoreError};
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};

use crate::buying_documents::CriteriaDocument;
use crate::documents::{read, written};

pub struct PurchaseStore {
    pool: SqlitePool,
}

impl PurchaseStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        purchase: &Purchase,
    ) -> Result<(), CommitError> {
        let criteria = purchase.criteria().map(CriteriaDocument::from);
        let criteria = criteria.map(|criteria| written(&criteria)).transpose()?;

        sqlx::query(
            "INSERT INTO purchases (task, criteria, version) VALUES (?, ?, ?) ON CONFLICT (task) DO NOTHING",
        )
        .bind(purchase.task().to_string())
        .bind(criteria)
        .bind(purchase.version())
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a purchase", &error.to_string()))?;

        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        purchase: &Purchase,
    ) -> Result<(), CommitError> {
        let criteria = purchase.criteria().map(CriteriaDocument::from);
        let criteria = criteria.map(|criteria| written(&criteria)).transpose()?;

        let updated = sqlx::query(
            "UPDATE purchases SET criteria = ?, version = ? WHERE task = ? AND version = ?",
        )
        .bind(criteria)
        .bind(purchase.version())
        .bind(purchase.task().to_string())
        .bind(purchase.version() - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed purchase", &error.to_string()))?;

        match updated.rows_affected() {
            0 => Err(CommitError::OutdatedPurchase(purchase.task())),
            _ => Ok(()),
        }
    }
}

#[derive(sqlx::FromRow)]
struct PurchaseRow {
    criteria: Option<String>,
    version: u32,
}

#[async_trait]
impl PurchaseRepository for PurchaseStore {
    async fn find(&self, task: TaskId) -> Result<Option<Purchase>, StoreError> {
        let row = sqlx::query_as::<_, PurchaseRow>(
            "SELECT criteria, version FROM purchases WHERE task = ?",
        )
        .bind(task.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a purchase", &error.to_string()))?;
        let Some(row) = row else {
            return Ok(None);
        };

        let criteria = row.criteria.as_deref().map(read::<CriteriaDocument>).transpose()?;
        let criteria = criteria
            .map(Criteria::try_from)
            .transpose()
            .map_err(|error| StoreError::new("read a purchase's criteria", &error.to_string()))?;

        Ok(Some(Purchase::restored(task, criteria, row.version)))
    }
}
