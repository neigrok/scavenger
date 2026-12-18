use async_trait::async_trait;
use sqlx::SqlitePool;
use telegram_actions::repositories::{ChatRepository, StoreError};
use telegram_domain::chat::{Chat, ChatId, History};
use telegram_domain::post::PostNumber;

pub struct ChatStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct ChatRow {
    id: i64,
    username: String,
    title: String,
    history: String,
    caught_up: Option<i32>,
}

impl ChatRow {
    fn into_chat(self) -> Result<Chat, StoreError> {
        let history = match self.history.as_str() {
            "walking" => History::Walking,
            "complete" => History::Complete,
            other => {
                return Err(StoreError::new(
                    "read a chat",
                    &format!("@{} has a history of \"{other}\"", self.username),
                ));
            }
        };

        let chat =
            Chat::new(ChatId::new(self.id), &self.username, &self.title).with_history(history);

        match self.caught_up {
            Some(caught_up) => Ok(chat.with_caught_up(PostNumber::new(caught_up))),
            None => Ok(chat),
        }
    }
}

impl ChatStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl ChatRepository for ChatStore {
    async fn put(&self, chat: &Chat) -> Result<(), StoreError> {
        let history = match chat.history() {
            History::Walking => "walking",
            History::Complete => "complete",
        };

        sqlx::query(
            "INSERT INTO chats (id, username, title, history, caught_up) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (id) DO UPDATE SET username = excluded.username, title = excluded.title, \
             history = excluded.history, caught_up = excluded.caught_up",
        )
        .bind(chat.id().value())
        .bind(chat.username())
        .bind(chat.title())
        .bind(history)
        .bind(chat.caught_up().map(|caught_up| caught_up.value()))
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("put a chat", &error.to_string()))?;

        Ok(())
    }

    async fn find(&self, id: ChatId) -> Result<Option<Chat>, StoreError> {
        let row = sqlx::query_as::<_, ChatRow>("SELECT * FROM chats WHERE id = ?")
            .bind(id.value())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a chat", &error.to_string()))?;

        row.map(ChatRow::into_chat).transpose()
    }

    async fn all(&self) -> Result<Vec<Chat>, StoreError> {
        let rows = sqlx::query_as::<_, ChatRow>("SELECT * FROM chats ORDER BY username")
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::new("list the chats", &error.to_string()))?;

        rows.into_iter().map(ChatRow::into_chat).collect()
    }
}
