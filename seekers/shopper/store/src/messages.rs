use async_trait::async_trait;
use shopper_actions::repositories::{MessageRepository, StoreError};
use shopper_domain::message::{Message, MessageNumber};
use shopper_domain::people::TelegramId;
use sqlx::SqlitePool;

pub struct MessageStore {
    pool: SqlitePool,
}

impl MessageStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    person: i64,
    number: i64,
    text: String,
    replying_to: Option<i64>,
}

impl From<MessageRow> for Message {
    fn from(row: MessageRow) -> Self {
        Message::new(
            TelegramId::new(row.person),
            MessageNumber::new(row.number),
            &row.text,
        )
        .with_replying_to(row.replying_to.map(MessageNumber::new))
    }
}

#[async_trait]
impl MessageRepository for MessageStore {
    async fn add(&self, message: &Message) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO messages (person, number, text, replying_to) VALUES (?, ?, ?, ?) \
             ON CONFLICT (person, number) DO NOTHING",
        )
        .bind(message.person().value())
        .bind(message.number().value())
        .bind(message.text())
        .bind(message.replying_to().map(MessageNumber::value))
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep a message", &error.to_string()))?;

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError> {
        let rows = sqlx::query_as::<_, MessageRow>(
            "SELECT * FROM (SELECT * FROM messages WHERE person = ? ORDER BY number DESC LIMIT ?) \
             ORDER BY number",
        )
        .bind(person.value())
        .bind(most as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a person's recent messages", &error.to_string()))?;

        Ok(rows.into_iter().map(Message::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_message_is_kept_once_by_its_chat_and_number_and_read_back_newest_last() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);

        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let messages = database.messages();

        messages.add(&Message::new(john, MessageNumber::new(1), "A grey sofa")).await.unwrap();
        messages.add(&Message::new(john, MessageNumber::new(1), "Sent again")).await.unwrap();
        messages.add(&Message::new(john, MessageNumber::new(3), "Under 500 AED")).await.unwrap();
        let bed = Message::new(john, MessageNumber::new(2), "Or a bed")
            .with_replying_to(Some(MessageNumber::new(1)));
        messages.add(&bed).await.unwrap();
        messages.add(&Message::new(jane, MessageNumber::new(1), "A bike")).await.unwrap();

        // opened again, as after a restart
        let reopened = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let all = reopened.messages().recent(john, 10).await.unwrap();
        let newest = reopened.messages().recent(john, 2).await.unwrap();

        let replying_to = all.iter().map(Message::replying_to).collect::<Vec<_>>();
        let all = all.iter().map(Message::text).collect::<Vec<_>>();
        let newest = newest.iter().map(Message::text).collect::<Vec<_>>();
        assert_eq!(all, ["A grey sofa", "Or a bed", "Under 500 AED"]);
        assert_eq!(newest, ["Or a bed", "Under 500 AED"]);
        assert_eq!(replying_to, [None, Some(MessageNumber::new(1)), None]);
    }
}
