use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, MessageRepository, StoreError};
use shopper_domain::message::{Message, MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use sqlx::{SqliteConnection, SqlitePool};

pub struct MessageStore {
    pool: SqlitePool,
}

impl MessageStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        message: &Message,
    ) -> Result<(), CommitError> {
        let id = message.id();
        let replying_to = message.replying_to().map(|replied| replied.number().value());

        let inserted = sqlx::query(
            "INSERT INTO messages (bot, person, number, text, replying_to) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id.bot().value())
        .bind(id.person().value())
        .bind(id.number().value())
        .bind(message.text())
        .bind(replying_to)
        .execute(connection)
        .await;

        match inserted {
            Ok(_) => Ok(()),
            Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
                Err(CommitError::KeptMessage(id))
            }
            Err(error) => Err(StoreError::new("keep a message", &error.to_string()).into()),
        }
    }
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    bot: i64,
    person: i64,
    number: i64,
    text: String,
    replying_to: Option<i64>,
}

impl From<MessageRow> for Message {
    fn from(row: MessageRow) -> Self {
        let in_chat = |number| {
            MessageId::new(
                TelegramId::new(row.bot),
                TelegramId::new(row.person),
                MessageNumber::new(number),
            )
        };

        Message::new(in_chat(row.number), &row.text).with_replying_to(row.replying_to.map(in_chat))
    }
}

#[async_trait]
impl MessageRepository for MessageStore {
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError> {
        let rows = sqlx::query_as::<_, MessageRow>(
            "SELECT * FROM (SELECT * FROM messages WHERE person = ? ORDER BY kept DESC LIMIT ?) \
             ORDER BY kept",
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
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_message_is_kept_once_by_its_bot_chat_and_number_and_read_back_in_the_order_kept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let message = |bot, person, number| {
            MessageId::new(TelegramId::new(bot), person, MessageNumber::new(number))
        };

        let database = Database::open(&path).await.unwrap();
        let batches = database.batches();

        let bed = Message::new(message(222, john, 2), "Or a bed")
            .with_replying_to(Some(message(222, john, 1)));
        let written = [
            Message::new(message(111, john, 1), "A grey sofa"),
            Message::new(message(111, john, 1), "Sent again"),
            Message::new(message(111, john, 3), "Under 500 AED"),
            Message::new(message(111, jane, 1), "A bike"),
            // the shopper changed bots, and the new one numbers John's chat from 1 again
            Message::new(message(222, john, 1), "Grey"),
            bed,
        ];
        let mut refused = Vec::new();
        for message in written {
            let mut batch = Batch::new();
            batch.write(Write::Message(message));
            refused.extend(batches.commit(&batch).await.err());
        }
        assert_eq!(refused, [CommitError::KeptMessage(message(111, john, 1))]);

        // opened again, as after a restart
        let reopened = Database::open(&path).await.unwrap();
        let all = reopened.messages().recent(john, 10).await.unwrap();
        let newest = reopened.messages().recent(john, 2).await.unwrap();

        let replying_to = all.iter().map(Message::replying_to).collect::<Vec<_>>();
        let all = all.iter().map(Message::text).collect::<Vec<_>>();
        let newest = newest.iter().map(Message::text).collect::<Vec<_>>();
        assert_eq!(all, ["A grey sofa", "Under 500 AED", "Grey", "Or a bed"]);
        assert_eq!(newest, ["Grey", "Or a bed"]);
        assert_eq!(replying_to, [None, None, None, Some(message(222, john, 1))]);
    }
}
