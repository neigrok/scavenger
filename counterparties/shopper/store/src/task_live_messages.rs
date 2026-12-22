use async_trait::async_trait;
use shopper_actions::repositories::{StoreError, TaskLiveMessageRepository};
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{TaskId, TaskLiveMessage};
use sqlx::SqlitePool;
use uuid::Uuid;

pub struct TaskLiveMessageStore {
    pool: SqlitePool,
}

impl TaskLiveMessageStore {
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
}

impl Row {
    fn live(self) -> Result<TaskLiveMessage, StoreError> {
        let task = Uuid::parse_str(&self.errand)
            .map(TaskId::new)
            .map_err(|error| StoreError::new("read a task live message", &error.to_string()))?;
        let message = MessageId::new(
            TelegramId::new(self.bot),
            TelegramId::new(self.person),
            MessageNumber::new(self.message),
        );
        Ok(TaskLiveMessage::new(task, message))
    }
}

#[async_trait]
impl TaskLiveMessageRepository for TaskLiveMessageStore {
    async fn find_by_message(
        &self,
        message: MessageId,
    ) -> Result<Option<TaskLiveMessage>, StoreError> {
        let row = sqlx::query_as::<_, Row>(
            "SELECT errand, bot, person, message FROM live_messages \
             WHERE bot = ? AND person = ? AND message = ?",
        )
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a task's live message", &error.to_string()))?;
        row.map(Row::live).transpose()
    }

    async fn by_task(&self, task: TaskId) -> Result<Option<TaskLiveMessage>, StoreError> {
        let row = sqlx::query_as::<_, Row>(
            "SELECT errand, bot, person, message FROM live_messages WHERE errand = ?",
        )
        .bind(task.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a task's live message", &error.to_string()))?;
        row.map(Row::live).transpose()
    }

    async fn put(&self, live: &TaskLiveMessage) -> Result<(), StoreError> {
        let message = live.message();
        sqlx::query(
            "INSERT INTO live_messages (errand, bot, person, message, is_settled) \
             VALUES (?, ?, ?, ?, 0) ON CONFLICT (errand) DO UPDATE SET \
             bot = excluded.bot, person = excluded.person, message = excluded.message, is_settled = 0",
        )
        .bind(live.task().to_string())
        .bind(message.bot().value())
        .bind(message.person().value())
        .bind(message.number().value())
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep a task live message", &error.to_string()))?;
        Ok(())
    }

    async fn unsettled(&self) -> Result<Vec<TaskLiveMessage>, StoreError> {
        let rows = sqlx::query_as::<_, Row>(
            "SELECT errand, bot, person, message FROM live_messages WHERE is_settled = 0 AND errand NOT IN \
             (SELECT id FROM errands)",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read unsettled task live messages", &error.to_string()))?;
        rows.into_iter().map(Row::live).collect()
    }

    async fn settle(&self, task: TaskId) -> Result<(), StoreError> {
        sqlx::query("UPDATE live_messages SET is_settled = 1 WHERE errand = ?")
            .bind(task.to_string())
            .execute(&self.pool)
            .await
            .map_err(|error| StoreError::new("settle a task live message", &error.to_string()))?;
        Ok(())
    }
}
