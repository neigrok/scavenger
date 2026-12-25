use async_trait::async_trait;
use shopper_actions::repositories::{ChoiceRepository, CommitError, StoreError};
use shopper_domain::choosing::choice::{Choice, Wake};
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};

use crate::choosing_documents::{NumbersDocument, WakeDocument};
use crate::documents::{read, written};

pub struct ChoiceStore {
    pool: SqlitePool,
}

impl ChoiceStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        choice: &Choice,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO choices (task, ads_read, wakes_on, version) VALUES (?, ?, ?, ?) \
             ON CONFLICT (task) DO NOTHING",
        )
        .bind(choice.task().to_string())
        .bind(written(&NumbersDocument::from(choice.read()))?)
        .bind(choice.wake().map(WakeDocument::from).as_ref().map(written).transpose()?)
        .bind(choice.version())
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a choice", &error.to_string()))?;

        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        choice: &Choice,
    ) -> Result<(), CommitError> {
        let updated = sqlx::query(
            "UPDATE choices SET ads_read = ?, wakes_on = ?, version = ? WHERE task = ? AND version = ?",
        )
        .bind(written(&NumbersDocument::from(choice.read()))?)
        .bind(choice.wake().map(WakeDocument::from).as_ref().map(written).transpose()?)
        .bind(choice.version())
        .bind(choice.task().to_string())
        .bind(choice.version() - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed choice", &error.to_string()))?;

        match updated.rows_affected() {
            0 => Err(CommitError::OutdatedChoice(choice.task())),
            _ => Ok(()),
        }
    }
}

#[derive(sqlx::FromRow)]
struct ChoiceRow {
    ads_read: String,
    wakes_on: Option<String>,
    version: u32,
}

#[async_trait]
impl ChoiceRepository for ChoiceStore {
    async fn find(&self, task: TaskId) -> Result<Option<Choice>, StoreError> {
        let row = sqlx::query_as::<_, ChoiceRow>(
            "SELECT ads_read, wakes_on, version FROM choices WHERE task = ?",
        )
        .bind(task.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a choice", &error.to_string()))?;
        let Some(row) = row else {
            return Ok(None);
        };

        let ads_read = read::<NumbersDocument>(&row.ads_read)?;
        let wake = row.wakes_on.as_deref().map(read::<WakeDocument>).transpose()?;

        Ok(Some(Choice::restored(
            task,
            ads_read.into(),
            wake.map(Wake::from),
            row.version,
        )))
    }
}
