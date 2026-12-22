use async_trait::async_trait;
use maintenance_actions::repositories::{CommitError, Page, SaidRepository, StoreError};
use maintenance_domain::ids::{ClientId, CommandName, QuestionKey, SaidId};
use maintenance_domain::said::{Said, What};
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

pub struct SaidStore {
    pool: SqlitePool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WhatRow {
    Answer { key: String, answer: String },
    Command { name: String, words: String },
}

#[derive(sqlx::FromRow)]
struct SaidRow {
    id: String,
    client: String,
    what: String,
}

impl TryFrom<SaidRow> for Said {
    type Error = StoreError;

    fn try_from(row: SaidRow) -> Result<Self, StoreError> {
        let unread =
            |reason: String| StoreError::new(&format!("read what was said as {}", row.id), &reason);

        let id = Uuid::parse_str(&row.id)
            .map_err(|error| unread(format!("its id is no uuid: {error}")))?;
        let what = match serde_json::from_str::<WhatRow>(&row.what) {
            Ok(WhatRow::Answer { key, answer }) => What::Answer {
                key: QuestionKey::new(&key).map_err(|error| unread(error.to_string()))?,
                answer,
            },
            Ok(WhatRow::Command { name, words }) => What::Command {
                name: CommandName::new(&name).map_err(|error| unread(error.to_string()))?,
                words,
            },
            Err(error) => return Err(unread(format!("it doesn't read: {error}"))),
        };

        Ok(Said::new(
            SaidId::from_uuid(id),
            ClientId::new(&row.client),
            what,
        ))
    }
}

impl SaidStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // said before, it is left as it is
    pub async fn insert(connection: &mut SqliteConnection, said: &Said) -> Result<(), CommitError> {
        let what = match said.what() {
            What::Answer { key, answer } => WhatRow::Answer {
                key: key.as_str().to_owned(),
                answer: answer.clone(),
            },
            What::Command { name, words } => WhatRow::Command {
                name: name.as_str().to_owned(),
                words: words.clone(),
            },
        };
        let what = serde_json::to_string(&what)
            .map_err(|error| StoreError::new("write what was said", &error.to_string()))?;

        sqlx::query(
            "INSERT INTO said (id, client, what) VALUES (?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(said.id().uuid().to_string())
        .bind(said.to().as_str())
        .bind(what)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep what was said", &error.to_string()))?;

        Ok(())
    }
}

#[async_trait]
impl SaidRepository for SaidStore {
    async fn waiting(&self, client: &ClientId, page: Page) -> Result<Vec<Said>, StoreError> {
        let rows = sqlx::query_as::<_, SaidRow>(
            "SELECT id, client, what FROM said WHERE client = ? ORDER BY seq LIMIT ? OFFSET ?",
        )
        .bind(client.as_str())
        .bind(page.limit())
        .bind(page.offset())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find what was said", &error.to_string()))?;

        rows.into_iter().map(Said::try_from).collect()
    }

    async fn find(&self, id: SaidId) -> Result<Option<Said>, StoreError> {
        let row = sqlx::query_as::<_, SaidRow>("SELECT id, client, what FROM said WHERE id = ?")
            .bind(id.uuid().to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find something that was said", &error.to_string()))?;

        row.map(Said::try_from).transpose()
    }

    async fn forget(&self, client: &ClientId, id: SaidId) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM said WHERE client = ? AND id = ?")
            .bind(client.as_str())
            .bind(id.uuid().to_string())
            .execute(&self.pool)
            .await
            .map_err(|error| StoreError::new("forget what was said", &error.to_string()))?;

        Ok(())
    }
}
