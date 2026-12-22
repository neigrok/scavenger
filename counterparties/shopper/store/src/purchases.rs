use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, PurchaseRepository, StoreError};
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::omission::{Heard, Omission, Stage};
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};

use crate::buying_documents::{CriteriaDocument, OmissionDocument};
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
        let omissions = purchase.omissions().iter().map(OmissionDocument::from);
        let omissions = written(&omissions.collect::<Vec<_>>())?;

        sqlx::query(
            "INSERT INTO purchases (task, criteria, omissions, heard_written, heard_finalists, version) \
             VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (task) DO NOTHING",
        )
        .bind(purchase.task().to_string())
        .bind(criteria)
        .bind(omissions)
        .bind(purchase.heard().at(Stage::Written) as i64)
        .bind(purchase.heard().at(Stage::Finalists) as i64)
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
        let omissions = purchase.omissions().iter().map(OmissionDocument::from);
        let omissions = written(&omissions.collect::<Vec<_>>())?;

        let updated = sqlx::query(
            "UPDATE purchases SET criteria = ?, omissions = ?, heard_written = ?, heard_finalists = ?, version = ? \
             WHERE task = ? AND version = ?",
        )
        .bind(criteria)
        .bind(omissions)
        .bind(purchase.heard().at(Stage::Written) as i64)
        .bind(purchase.heard().at(Stage::Finalists) as i64)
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
    omissions: String,
    heard_written: u32,
    heard_finalists: u32,
    version: u32,
}

#[async_trait]
impl PurchaseRepository for PurchaseStore {
    async fn find(&self, task: TaskId) -> Result<Option<Purchase>, StoreError> {
        let row = sqlx::query_as::<_, PurchaseRow>(
            "SELECT criteria, omissions, heard_written, heard_finalists, version FROM purchases WHERE task = ?",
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

        let omissions = read::<Vec<OmissionDocument>>(&row.omissions)?;
        let omissions = omissions.into_iter().map(Omission::from).collect();

        Ok(Some(Purchase::restored(
            task,
            criteria,
            omissions,
            Heard::new(row.heard_written as usize, row.heard_finalists as usize),
            row.version,
        )))
    }
}
