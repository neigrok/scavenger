use async_trait::async_trait;
use shopper_actions::repositories::{StoreError, TaskShowingRepository};
use shopper_domain::listing::ListingNumber;
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{TaskId, TaskShowing};
use sqlx::SqlitePool;
use uuid::Uuid;

pub struct TaskShowingStore {
    pool: SqlitePool,
}

impl TaskShowingStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    errand: String,
    bot: i64,
    person: i64,
    message: i64,
    candidates: String,
}

impl Row {
    fn showing(self) -> Result<TaskShowing, StoreError> {
        let task = Uuid::parse_str(&self.errand)
            .map(TaskId::new)
            .map_err(|e| StoreError::new("read a task showing", &e.to_string()))?;
        let message = MessageId::new(
            TelegramId::new(self.bot),
            TelegramId::new(self.person),
            MessageNumber::new(self.message),
        );
        let numbers: Vec<u32> = serde_json::from_str(&self.candidates)
            .map_err(|e| StoreError::new("read a task showing", &e.to_string()))?;
        Ok(TaskShowing::new(
            task,
            message,
            numbers.into_iter().map(ListingNumber::new).collect(),
        ))
    }
}

#[async_trait]
impl TaskShowingRepository for TaskShowingStore {
    async fn put(&self, showing: &TaskShowing) -> Result<(), StoreError> {
        let message = showing.message();
        let numbers = serde_json::to_string(
            &showing.listings().iter().map(|n| n.value()).collect::<Vec<_>>(),
        )
        .map_err(|e| StoreError::new("write a task showing", &e.to_string()))?;
        sqlx::query(
            "INSERT INTO showings (bot, person, message, errand, candidates) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (bot, person, message) DO UPDATE SET errand = excluded.errand, candidates = excluded.candidates",
        )
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .bind(showing.task().to_string())
        .bind(numbers)
        .execute(&self.pool)
        .await
        .map_err(|e| StoreError::new("keep a task showing", &e.to_string()))?;
        Ok(())
    }

    async fn find(&self, message: MessageId) -> Result<Option<TaskShowing>, StoreError> {
        let row = sqlx::query_as::<_, Row>(
            "SELECT errand, bot, person, message, candidates FROM showings \
             WHERE bot = ? AND person = ? AND message = ?",
        )
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| StoreError::new("find a task showing", &e.to_string()))?;
        row.map(Row::showing).transpose()
    }
}
