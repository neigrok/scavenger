use async_trait::async_trait;
use shopper_actions::repositories::{MessageRepository, StoreError};
use shopper_domain::message::{Message, MessageNumber, MessageState};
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
    state: String,
}

impl From<&Message> for MessageRow {
    fn from(message: &Message) -> Self {
        let state = match message.state() {
            MessageState::Waiting => "waiting",
            MessageState::Answered => "answered",
        };

        Self {
            person: message.person().value(),
            number: message.number().value(),
            text: message.text().to_owned(),
            state: state.to_owned(),
        }
    }
}

impl TryFrom<MessageRow> for Message {
    type Error = StoreError;

    fn try_from(row: MessageRow) -> Result<Self, StoreError> {
        let state = match row.state.as_str() {
            "waiting" => MessageState::Waiting,
            "answered" => MessageState::Answered,
            other => {
                return Err(StoreError::new(
                    "read a message",
                    &format!("message {} is in a state called \"{other}\"", row.number),
                ));
            }
        };

        let message = Message::new(
            TelegramId::new(row.person),
            MessageNumber::new(row.number),
            &row.text,
        );

        Ok(message.with_state(state))
    }
}

#[async_trait]
impl MessageRepository for MessageStore {
    async fn add(&self, message: &Message) -> Result<(), StoreError> {
        let row = MessageRow::from(message);

        sqlx::query(
            "INSERT INTO messages (person, number, text, state) VALUES (?, ?, ?, ?) \
             ON CONFLICT (person, number) DO NOTHING",
        )
        .bind(row.person)
        .bind(row.number)
        .bind(row.text)
        .bind(row.state)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep a message", &error.to_string()))?;

        Ok(())
    }

    async fn waiting(&self, person: TelegramId) -> Result<Vec<Message>, StoreError> {
        let rows = sqlx::query_as::<_, MessageRow>(
            "SELECT * FROM messages WHERE person = ? AND state = 'waiting' ORDER BY number",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| {
            StoreError::new(
                "find the messages waiting for an answer",
                &error.to_string(),
            )
        })?;

        rows.into_iter().map(Message::try_from).collect()
    }

    async fn put_all(&self, messages: &[Message]) -> Result<(), StoreError> {
        let failed = |error: sqlx::Error| StoreError::new("put messages", &error.to_string());
        let mut transaction = self.pool.begin().await.map_err(failed)?;

        for message in messages {
            let row = MessageRow::from(message);

            sqlx::query(
                "INSERT INTO messages (person, number, text, state) VALUES (?, ?, ?, ?) \
                 ON CONFLICT (person, number) DO UPDATE SET text = excluded.text, state = excluded.state",
            )
            .bind(row.person)
            .bind(row.number)
            .bind(row.text)
            .bind(row.state)
            .execute(&mut *transaction)
            .await
            .map_err(failed)?;
        }

        transaction.commit().await.map_err(failed)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_message_is_kept_once_by_its_chat_and_number_and_waits_until_it_is_answered() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);

        let lines = |messages: Vec<Message>| {
            messages
                .iter()
                .map(|message| format!("{} {}", message.number().value(), message.text()))
                .collect::<Vec<_>>()
        };

        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let messages = database.messages();
        let sofa = Message::new(john, MessageNumber::new(1), "A grey sofa");

        messages.add(&sofa).await.unwrap();
        messages.add(&Message::new(john, MessageNumber::new(1), "Sent again")).await.unwrap();
        messages.add(&Message::new(john, MessageNumber::new(2), "Under 500 AED")).await.unwrap();
        messages.add(&Message::new(jane, MessageNumber::new(1), "A bike")).await.unwrap();
        let kept = messages.waiting(john).await.unwrap();

        messages.put_all(&[sofa.answered()]).await.unwrap();
        // opened again, as after a restart
        let reopened = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let waiting = reopened.messages().waiting(john).await.unwrap();

        assert_eq!(lines(kept), ["1 A grey sofa", "2 Under 500 AED"]);
        assert_eq!(lines(waiting), ["2 Under 500 AED"]);
    }
}
