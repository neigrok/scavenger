use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, SellerAnswerRepository, StoreError};
use shopper_domain::buying::seller_answer::SellerAnswer;
use shopper_domain::buying::value::{Value, Variable};
use shopper_domain::listing::ListingNumber;
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};

use crate::buying_documents::ValueDocument;
use crate::documents::{milliseconds, read, time, written};

pub struct SellerAnswerStore {
    pool: SqlitePool,
}

impl SellerAnswerStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // in place of what the seller answered to the same before
    pub async fn put(
        connection: &mut SqliteConnection,
        answer: &SellerAnswer,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO seller_answers (task, listing, variable, value, says, told_at) \
             VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (task, listing, variable) DO UPDATE SET \
             value = excluded.value, says = excluded.says, told_at = excluded.told_at",
        )
        .bind(answer.task().to_string())
        .bind(answer.listing().value())
        .bind(answer.variable().as_str())
        .bind(written(&ValueDocument::from(answer.value()))?)
        .bind(answer.says())
        .bind(milliseconds(answer.told_at()))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a seller's answer", &error.to_string()))?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct SellerAnswerRow {
    listing: u32,
    variable: String,
    value: String,
    says: String,
    told_at: i64,
}

#[async_trait]
impl SellerAnswerRepository for SellerAnswerStore {
    async fn by_task(&self, task: TaskId) -> Result<Vec<SellerAnswer>, StoreError> {
        let rows = sqlx::query_as::<_, SellerAnswerRow>(
            "SELECT listing, variable, value, says, told_at FROM seller_answers \
             WHERE task = ? ORDER BY listing, variable",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's sellers' answers", &error.to_string()))?;

        let answers = rows.into_iter().map(|row| {
            Ok(SellerAnswer::new(
                task,
                ListingNumber::new(row.listing),
                Variable::new(&row.variable),
                Value::from(read::<ValueDocument>(&row.value)?),
                &row.says,
                time(row.told_at)?,
            ))
        });

        answers.collect()
    }
}
