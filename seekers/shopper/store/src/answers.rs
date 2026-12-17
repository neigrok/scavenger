use async_trait::async_trait;
use shopper_actions::repositories::{AnswerRepository, StoreError};
use shopper_domain::answer::{Answer, Delivery};
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;
use sqlx::SqlitePool;

pub struct AnswerStore {
    pool: SqlitePool,
}

impl AnswerStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct AnswerRow {
    person: i64,
    answering: i64,
    text: String,
    delivery: String,
    sent_as: Option<i64>,
}

impl From<&Answer> for AnswerRow {
    fn from(answer: &Answer) -> Self {
        let (delivery, sent_as) = match answer.delivery() {
            Delivery::Unsent => ("unsent", None),
            Delivery::Sent(message) => ("sent", message),
            Delivery::Refused => ("refused", None),
        };

        Self {
            person: answer.person().value(),
            answering: answer.answering().value(),
            text: answer.text().to_owned(),
            delivery: delivery.to_owned(),
            sent_as: sent_as.map(MessageNumber::value),
        }
    }
}

impl TryFrom<AnswerRow> for Answer {
    type Error = StoreError;

    fn try_from(row: AnswerRow) -> Result<Self, StoreError> {
        let delivery = match row.delivery.as_str() {
            "unsent" => Delivery::Unsent,
            "sent" => Delivery::Sent(row.sent_as.map(MessageNumber::new)),
            "refused" => Delivery::Refused,
            other => {
                return Err(StoreError::new(
                    "read an answer",
                    &format!(
                        "the answer to message {} has a delivery called \"{other}\"",
                        row.answering
                    ),
                ));
            }
        };

        let answer = Answer::new(
            TelegramId::new(row.person),
            MessageNumber::new(row.answering),
            &row.text,
        );

        Ok(answer.with_delivery(delivery))
    }
}

#[async_trait]
impl AnswerRepository for AnswerStore {
    async fn add(&self, answer: &Answer) -> Result<(), StoreError> {
        let row = AnswerRow::from(answer);

        sqlx::query("INSERT INTO answers (person, answering, text, delivery) VALUES (?, ?, ?, ?)")
            .bind(row.person)
            .bind(row.answering)
            .bind(row.text)
            .bind(row.delivery)
            .execute(&self.pool)
            .await
            .map_err(|error| StoreError::new("keep an answer", &error.to_string()))?;

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError> {
        let rows = sqlx::query_as::<_, AnswerRow>(
            "SELECT * FROM (SELECT * FROM answers WHERE person = ? ORDER BY answering DESC LIMIT ?) \
             ORDER BY answering",
        )
        .bind(person.value())
        .bind(most as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a person's recent answers", &error.to_string()))?;

        rows.into_iter().map(Answer::try_from).collect()
    }

    async fn unsent(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        let rows = sqlx::query_as::<_, AnswerRow>(
            "SELECT * FROM answers WHERE person = ? AND delivery = 'unsent' ORDER BY answering",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the answers to send", &error.to_string()))?;

        rows.into_iter().map(Answer::try_from).collect()
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let row = AnswerRow::from(answer);

        sqlx::query(
            "INSERT INTO answers (person, answering, text, delivery, sent_as) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (person, answering) DO UPDATE SET \
             text = excluded.text, delivery = excluded.delivery, sent_as = excluded.sent_as",
        )
        .bind(row.person)
        .bind(row.answering)
        .bind(row.text)
        .bind(row.delivery)
        .bind(row.sent_as)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("put an answer", &error.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn an_answer_is_kept_once_per_message_it_read_and_waits_unsent_until_it_is_put_sent() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);

        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let answers = database.answers();
        let colour = Answer::new(john, MessageNumber::new(2), "Which colour?");

        answers.add(&colour).await.unwrap();
        answers.add(&Answer::new(john, MessageNumber::new(4), "Grey it is")).await.unwrap();
        answers.add(&Answer::new(jane, MessageNumber::new(1), "Which bike?")).await.unwrap();
        let twice = answers.add(&Answer::new(john, MessageNumber::new(2), "Again")).await;

        answers.put(&colour.sent(MessageNumber::new(3))).await.unwrap();
        let blank = Answer::new(john, MessageNumber::new(3), " ");
        answers.add(&blank).await.unwrap();
        answers.put(&blank.refused()).await.unwrap();
        let unsent = answers.unsent(john).await.unwrap();
        let recent = answers.recent(john, 10).await.unwrap();

        let unsent = unsent.iter().map(Answer::text).collect::<Vec<_>>();
        let recent = recent
            .iter()
            .map(|answer| format!("{} {:?}", answer.text(), answer.delivery()))
            .collect::<Vec<_>>();
        assert_eq!(
            twice.map_err(|error| error.to_string()),
            Err("the store can't keep an answer: error returned from database: (code: 1555) UNIQUE \
                 constraint failed: answers.person, answers.answering"
                .to_owned())
        );
        assert_eq!(unsent, ["Grey it is"]);
        assert_eq!(
            recent,
            [
                "Which colour? Sent(Some(MessageNumber(3)))",
                "  Refused",
                "Grey it is Unsent"
            ]
        );
    }
}
