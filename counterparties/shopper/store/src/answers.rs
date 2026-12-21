use async_trait::async_trait;
use shopper_actions::repositories::{AnswerRepository, StoreError};
use shopper_domain::answer::{Answer, AnswerId, Delivery, Reaction};
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use sqlx::{SqliteConnection, SqlitePool};

pub struct AnswerStore {
    pool: SqlitePool,
}

impl AnswerStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        answer: &Answer,
    ) -> Result<(), shopper_actions::repositories::CommitError> {
        let row = AnswerRow::from(answer);

        sqlx::query(
            "INSERT INTO answers (person, answering_bot, answering, text, reaction, delivery) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(row.person)
        .bind(row.answering_bot)
        .bind(row.answering)
        .bind(row.text)
        .bind(row.reaction)
        .bind(row.delivery)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep an answer", &error.to_string()))?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct AnswerRow {
    kept: i64,
    person: i64,
    answering_bot: i64,
    answering: i64,
    text: String,
    reaction: Option<String>,
    delivery: String,
    sent_by: Option<i64>,
    sent_as: Option<i64>,
}

impl From<&Answer> for AnswerRow {
    fn from(answer: &Answer) -> Self {
        let answering = answer.answering();
        let (delivery, sent) = match answer.delivery() {
            Delivery::Unsent => ("unsent", None),
            Delivery::Sent(message) => ("sent", message),
            Delivery::Refused => ("refused", None),
        };

        Self {
            kept: answer.id().map(AnswerId::value).unwrap_or(0),
            person: answering.person().value(),
            answering_bot: answering.bot().value(),
            answering: answering.number().value(),
            text: answer.text().to_owned(),
            reaction: answer.reaction().map(|reaction| reaction.emoji().to_owned()),
            delivery: delivery.to_owned(),
            sent_by: sent.map(|sent| sent.bot().value()),
            sent_as: sent.map(|sent| sent.number().value()),
        }
    }
}

impl TryFrom<AnswerRow> for Answer {
    type Error = StoreError;

    fn try_from(row: AnswerRow) -> Result<Self, StoreError> {
        let person = TelegramId::new(row.person);
        // the store checks that an answer is sent by a bot as one of its messages, or not at all
        let sent = row.sent_by.zip(row.sent_as).map(|(bot, number)| {
            MessageId::new(TelegramId::new(bot), person, MessageNumber::new(number))
        });

        let delivery = match row.delivery.as_str() {
            "unsent" => Delivery::Unsent,
            "sent" => Delivery::Sent(sent),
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

        let reaction = match row.reaction.as_deref().map(Reaction::from_emoji) {
            None => None,
            Some(Some(reaction)) => Some(reaction),
            Some(None) => {
                return Err(StoreError::new(
                    "read an answer",
                    &format!(
                        "the answer to message {} reacts with {:?}, which the shopper doesn't",
                        row.answering, row.reaction
                    ),
                ));
            }
        };

        let answering = MessageId::new(
            TelegramId::new(row.answering_bot),
            person,
            MessageNumber::new(row.answering),
        );

        Ok(Answer::restored(
            AnswerId::new(row.kept),
            answering,
            &row.text,
            reaction,
            delivery,
        ))
    }
}

#[async_trait]
impl AnswerRepository for AnswerStore {
    async fn add(&self, answer: &Answer) -> Result<(), StoreError> {
        let row = AnswerRow::from(answer);

        sqlx::query(
            "INSERT INTO answers (person, answering_bot, answering, text, reaction, delivery) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(row.person)
        .bind(row.answering_bot)
        .bind(row.answering)
        .bind(row.text)
        .bind(row.reaction)
        .bind(row.delivery)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep an answer", &error.to_string()))?;

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError> {
        let rows = sqlx::query_as::<_, AnswerRow>(
            "SELECT * FROM (SELECT * FROM answers WHERE person = ? ORDER BY kept DESC LIMIT ?) \
             ORDER BY kept",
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
            "SELECT * FROM answers WHERE person = ? AND delivery = 'unsent' ORDER BY kept",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the answers to send", &error.to_string()))?;

        rows.into_iter().map(Answer::try_from).collect()
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let row = AnswerRow::from(answer);

        match answer.id() {
            Some(id) => {
                sqlx::query(
                    "UPDATE answers SET text = ?, reaction = ?, delivery = ?, sent_by = ?, sent_as = ? \
                     WHERE kept = ?",
                )
                .bind(row.text)
                .bind(row.reaction)
                .bind(row.delivery)
                .bind(row.sent_by)
                .bind(row.sent_as)
                .bind(id.value())
                .execute(&self.pool)
                .await
                .map_err(|error| StoreError::new("put an answer", &error.to_string()))?;
            }
            None => {
                sqlx::query(
                    "UPDATE answers SET text = ?, reaction = ?, delivery = ?, sent_by = ?, sent_as = ? \
                     WHERE answering_bot = ? AND person = ? AND answering = ?",
                )
                .bind(row.text)
                .bind(row.reaction)
                .bind(row.delivery)
                .bind(row.sent_by)
                .bind(row.sent_as)
                .bind(row.answering_bot)
                .bind(row.person)
                .bind(row.answering)
                .execute(&self.pool)
                .await
                .map_err(|error| StoreError::new("put an answer", &error.to_string()))?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn answers_are_kept_by_their_own_id_one_after_another_and_waits_unsent_until_put_sent() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let message = |bot, person, number| {
            MessageId::new(TelegramId::new(bot), person, MessageNumber::new(number))
        };

        let database = Database::open(&path).await.unwrap();
        let answers = database.answers();
        let colour = Answer::new(message(111, john, 2), "Which colour?");

        answers.add(&colour).await.unwrap();
        answers.add(&Answer::new(message(111, john, 4), "Grey it is")).await.unwrap();
        answers.add(&Answer::new(message(111, jane, 1), "Which bike?")).await.unwrap();
        let thanks = Answer::new(message(111, john, 6), "").with_reaction(Some(Reaction::Glad));
        answers.add(&thanks).await.unwrap();
        let thanks = answers
            .unsent(john)
            .await
            .unwrap()
            .into_iter()
            .find(|a| a.answering() == message(111, john, 6))
            .unwrap();
        answers.put(&thanks.sent(None)).await.unwrap();
        // an answer comes to a task's report too, with the same newest message it last read
        answers.add(&Answer::new(message(111, john, 2), "Again")).await.unwrap();

        let colour = answers
            .recent(john, 10)
            .await
            .unwrap()
            .into_iter()
            .find(|a| a.text() == "Which colour?")
            .unwrap();
        answers.put(&colour.sent(Some(message(222, john, 1)))).await.unwrap();
        let blank = Answer::new(message(222, john, 2), " ");
        answers.add(&blank).await.unwrap();
        let blank =
            answers.unsent(john).await.unwrap().into_iter().find(|a| a.text() == " ").unwrap();
        answers.put(&blank.refused()).await.unwrap();
        let unsent = answers.unsent(john).await.unwrap();
        let recent = answers.recent(john, 10).await.unwrap();

        let unsent = unsent.iter().map(Answer::text).collect::<Vec<_>>();
        let recent = recent
            .iter()
            .map(|answer| {
                let said = match answer.reaction() {
                    Some(reaction) => format!("{}{}", answer.text(), reaction.emoji()),
                    None => answer.text().to_owned(),
                };

                match answer.delivery() {
                    Delivery::Sent(Some(sent)) => {
                        let number = sent.number().value();
                        format!("{said}: sent as {number} of bot {}", sent.bot())
                    }
                    delivery @ (Delivery::Unsent | Delivery::Sent(None) | Delivery::Refused) => {
                        format!("{said}: {delivery:?}")
                    }
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(unsent, ["Grey it is", "Again"]);
        assert_eq!(
            recent,
            [
                "Which colour?: sent as 1 of bot 222",
                "Grey it is: Unsent",
                "❤: Sent(None)",
                "Again: Unsent",
                " : Refused"
            ]
        );
    }
}
