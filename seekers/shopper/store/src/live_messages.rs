use async_trait::async_trait;
use shopper_actions::repositories::{LiveMessageRepository, StoreError};
use shopper_domain::errand::ErrandId;
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::showing::LiveMessage;
use sqlx::SqlitePool;
use uuid::Uuid;

pub struct LiveMessageStore {
    pool: SqlitePool,
}

impl LiveMessageStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct LiveMessageRow {
    errand: String,
    bot: i64,
    person: i64,
    message: i64,
    is_settled: bool,
}

impl TryFrom<LiveMessageRow> for LiveMessage {
    type Error = StoreError;

    fn try_from(row: LiveMessageRow) -> Result<Self, StoreError> {
        let errand = Uuid::parse_str(&row.errand).map_err(|error| {
            let reason = format!("its errand \"{}\" is no uuid: {error}", row.errand);
            StoreError::new("read a live message", &reason)
        })?;
        let message = MessageId::new(
            TelegramId::new(row.bot),
            TelegramId::new(row.person),
            MessageNumber::new(row.message),
        );

        Ok(LiveMessage::new(ErrandId::new(errand), message).with_settled(row.is_settled))
    }
}

#[async_trait]
impl LiveMessageRepository for LiveMessageStore {
    async fn find(&self, message: MessageId) -> Result<Option<LiveMessage>, StoreError> {
        let row = sqlx::query_as::<_, LiveMessageRow>(
            "SELECT * FROM live_messages WHERE bot = ? AND person = ? AND message = ?",
        )
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a live message", &error.to_string()))?;

        row.map(LiveMessage::try_from).transpose()
    }

    async fn by_errand(&self, errand: ErrandId) -> Result<Option<LiveMessage>, StoreError> {
        let row =
            sqlx::query_as::<_, LiveMessageRow>("SELECT * FROM live_messages WHERE errand = ?")
                .bind(errand.to_string())
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| StoreError::new("find a live message", &error.to_string()))?;

        row.map(LiveMessage::try_from).transpose()
    }

    async fn unsettled(&self, person: TelegramId) -> Result<Vec<LiveMessage>, StoreError> {
        let rows = sqlx::query_as::<_, LiveMessageRow>(
            "SELECT * FROM live_messages WHERE person = ? AND is_settled = 0 ORDER BY kept",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the live messages to redraw", &error.to_string()))?;

        rows.into_iter().map(LiveMessage::try_from).collect()
    }

    async fn put(&self, live: &LiveMessage) -> Result<(), StoreError> {
        let message = live.message();

        sqlx::query(
            "INSERT INTO live_messages (errand, bot, person, message, is_settled) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (errand) DO UPDATE SET \
             bot = excluded.bot, message = excluded.message, is_settled = excluded.is_settled",
        )
        .bind(live.errand().to_string())
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .bind(live.is_settled())
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep a live message", &error.to_string()))?;

        Ok(())
    }
}
