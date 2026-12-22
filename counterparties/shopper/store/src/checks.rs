use async_trait::async_trait;
use shopper_actions::repositories::{CheckRepository, CommitError, StoreError};
use shopper_domain::buying::check::{Check, Checked, Correction};
use shopper_domain::listing::{FindingPlace, ListingNumber};
use shopper_domain::search::OrderId;
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::buying_documents::CorrectionDocument;
use crate::documents::{milliseconds, read, time, written};

pub struct CheckStore {
    pool: SqlitePool,
}

impl CheckStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // in place of what came of reading it before
    pub async fn put(connection: &mut SqliteConnection, check: &Check) -> Result<(), CommitError> {
        let corrections = check.checked().corrections().iter().map(CorrectionDocument::from);
        let corrections = written(&corrections.collect::<Vec<_>>())?;
        let doubts = written(&check.checked().doubts())?;

        sqlx::query(
            "INSERT INTO checks (task, listing, order_id, slot, corrections, doubts, checked_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (task, listing) DO UPDATE SET \
             order_id = excluded.order_id, slot = excluded.slot, corrections = excluded.corrections, \
             doubts = excluded.doubts, checked_at = excluded.checked_at",
        )
        .bind(check.task().to_string())
        .bind(check.listing().value())
        .bind(check.place().order().uuid().to_string())
        .bind(check.place().slot() as i64)
        .bind(corrections)
        .bind(doubts)
        .bind(milliseconds(check.checked_at()))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a check", &error.to_string()))?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct CheckRow {
    listing: u32,
    order_id: String,
    slot: i64,
    corrections: String,
    doubts: String,
    checked_at: i64,
}

#[async_trait]
impl CheckRepository for CheckStore {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Check>, StoreError> {
        let rows = sqlx::query_as::<_, CheckRow>(
            "SELECT listing, order_id, slot, corrections, doubts, checked_at FROM checks \
             WHERE task = ? ORDER BY listing",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's checks", &error.to_string()))?;

        let checks = rows.into_iter().map(|row| {
            let order = Uuid::parse_str(&row.order_id)
                .map_err(|error| StoreError::new("read a check", &error.to_string()))?;
            let corrections = read::<Vec<CorrectionDocument>>(&row.corrections)?;
            let corrections = corrections.into_iter().map(Correction::from).collect();

            Ok(Check::new(
                task,
                ListingNumber::new(row.listing),
                FindingPlace::new(OrderId::new(order), row.slot as u64),
                Checked::new(corrections, read(&row.doubts)?),
                time(row.checked_at)?,
            ))
        });

        checks.collect()
    }
}
