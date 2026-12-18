use async_trait::async_trait;
use shopper_actions::repositories::{ShowingRepository, StoreError};
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::ErrandId;
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::showing::Showing;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{read, written};

pub struct ShowingStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct ShowingRow {
    bot: i64,
    person: i64,
    message: i64,
    errand: String,
    candidates: String,
}

impl TryFrom<ShowingRow> for Showing {
    type Error = StoreError;

    fn try_from(row: ShowingRow) -> Result<Self, StoreError> {
        let errand = Uuid::parse_str(&row.errand).map_err(|error| {
            let reason = format!("its errand \"{}\" is no uuid: {error}", row.errand);
            StoreError::new("read a showing", &reason)
        })?;
        let candidates = read::<Vec<u32>>(&row.candidates)?.into_iter().map(CandidateNumber::new);

        let message = MessageId::new(
            TelegramId::new(row.bot),
            TelegramId::new(row.person),
            MessageNumber::new(row.message),
        );

        Ok(Showing::new(
            message,
            ErrandId::new(errand),
            candidates.collect(),
        ))
    }
}

impl ShowingStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        showing: &Showing,
    ) -> Result<(), StoreError> {
        let message = showing.message();
        let candidates = showing.candidates().iter().map(|number| number.value());

        sqlx::query(
            "INSERT INTO showings (bot, person, message, errand, candidates) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .bind(showing.errand().to_string())
        .bind(written(&candidates.collect::<Vec<_>>())?)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a showing", &error.to_string()))?;

        Ok(())
    }
}

#[async_trait]
impl ShowingRepository for ShowingStore {
    async fn find(&self, message: MessageId) -> Result<Option<Showing>, StoreError> {
        let row = sqlx::query_as::<_, ShowingRow>(
            "SELECT * FROM showings WHERE bot = ? AND person = ? AND message = ?",
        )
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a showing", &error.to_string()))?;

        row.map(Showing::try_from).transpose()
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Showing>, StoreError> {
        let rows = sqlx::query_as::<_, ShowingRow>(
            "SELECT * FROM (SELECT * FROM showings WHERE person = ? ORDER BY kept DESC LIMIT ?) \
             ORDER BY kept",
        )
        .bind(person.value())
        .bind(most as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read what a person was shown", &error.to_string()))?;

        rows.into_iter().map(Showing::try_from).collect()
    }

    async fn add(&self, showing: &Showing) -> Result<(), StoreError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| StoreError::new("keep a showing", &error.to_string()))?;

        Self::insert(&mut connection, showing).await
    }
}
