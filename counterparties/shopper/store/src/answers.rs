use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shopper_actions::repositories::{AnswerRepository, StoreError};
use shopper_domain::answer::{Answer, AnswerId, Delivery, Reaction, Showing};
use shopper_domain::listing::ListingNumber;
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{read, written};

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
        let row = AnswerRow::new(answer)?;

        sqlx::query(
            "INSERT INTO answers (person, answering_bot, answering, text, reaction, delivery, showings) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row.person)
        .bind(row.answering_bot)
        .bind(row.answering)
        .bind(row.text)
        .bind(row.reaction)
        .bind(row.delivery)
        .bind(row.showings)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep an answer", &error.to_string()))?;

        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "as", rename_all = "snake_case")]
enum ShowingDocument {
    Advised { task: Uuid, listing: u32 },
    Listing { task: Uuid, listing: u32 },
}

impl From<Showing> for ShowingDocument {
    fn from(showing: Showing) -> Self {
        match showing {
            Showing::Advised(task, listing) => Self::Advised {
                task: task.uuid(),
                listing: listing.value(),
            },
            Showing::Listing(task, listing) => Self::Listing {
                task: task.uuid(),
                listing: listing.value(),
            },
        }
    }
}

impl From<ShowingDocument> for Showing {
    fn from(document: ShowingDocument) -> Self {
        match document {
            ShowingDocument::Advised { task, listing } => {
                Showing::Advised(TaskId::new(task), ListingNumber::new(listing))
            }
            ShowingDocument::Listing { task, listing } => {
                Showing::Listing(TaskId::new(task), ListingNumber::new(listing))
            }
        }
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
    showings: String,
}

impl AnswerRow {
    fn new(answer: &Answer) -> Result<Self, StoreError> {
        let answering = answer.answering();
        let (delivery, sent) = match answer.delivery() {
            Delivery::Unsent => ("unsent", None),
            Delivery::Sent(message) => ("sent", message),
            Delivery::Refused => ("refused", None),
        };

        let showings = answer.showings().iter().copied().map(ShowingDocument::from);
        let showings = written(&showings.collect::<Vec<_>>())?;

        Ok(Self {
            kept: answer.id().map(AnswerId::value).unwrap_or(0),
            person: answering.person().value(),
            answering_bot: answering.bot().value(),
            answering: answering.number().value(),
            text: answer.text().to_owned(),
            reaction: answer.reaction().map(|reaction| reaction.emoji().to_owned()),
            delivery: delivery.to_owned(),
            sent_by: sent.map(|sent| sent.bot().value()),
            sent_as: sent.map(|sent| sent.number().value()),
            showings,
        })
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

        let showings = read::<Vec<ShowingDocument>>(&row.showings)?;
        let showings = showings.into_iter().map(Showing::from).collect();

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
            showings,
        ))
    }
}

#[async_trait]
impl AnswerRepository for AnswerStore {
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

    async fn undelivered(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        let rows = sqlx::query_as::<_, AnswerRow>(
            "SELECT * FROM answers WHERE person = ? AND (delivery = 'unsent' OR showings <> '[]') \
             ORDER BY kept",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the answers to send", &error.to_string()))?;

        rows.into_iter().map(Answer::try_from).collect()
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let row = AnswerRow::new(answer)?;

        sqlx::query(
            "UPDATE answers SET text = ?, reaction = ?, delivery = ?, sent_by = ?, sent_as = ?, showings = ? \
             WHERE kept = ?",
        )
        .bind(row.text)
        .bind(row.reaction)
        .bind(row.delivery)
        .bind(row.sent_by)
        .bind(row.sent_as)
        .bind(row.showings)
        .bind(row.kept)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("put an answer", &error.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn answers_are_kept_by_their_own_id_and_wait_until_their_words_and_showings_went_out() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let answers = database.answers();
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let message = |bot, person, number| {
            MessageId::new(TelegramId::new(bot), person, MessageNumber::new(number))
        };

        let task = TaskId::new(Uuid::from_u128(1));
        let advised = Showing::Advised(task, ListingNumber::new(3));
        let listing = Showing::Listing(task, ListingNumber::new(4));
        let mut batch = Batch::new();
        for answer in [
            Answer::new(message(111, john, 2), "Which colour?"),
            Answer::new(message(111, john, 4), "Grey it is"),
            Answer::new(message(111, jane, 1), "Which bike?"),
            Answer::new(message(111, john, 6), "").with_reaction(Some(Reaction::Glad)),
            // an answer comes to a task's report too, with the same newest message it last read
            Answer::new(message(111, john, 2), "Two are worth it")
                .with_showings(vec![advised, listing]),
            Answer::new(message(222, john, 2), " "),
        ] {
            batch.write(Write::Answer(answer));
        }
        database.batches().commit(&batch).await.unwrap();

        let waiting = answers.undelivered(john).await.unwrap();
        let [colour, _, thanks, advice, blank] = &waiting[..] else {
            panic!("{waiting:?}");
        };
        answers.put(&colour.clone().sent(Some(message(222, john, 1)))).await.unwrap();
        answers.put(&thanks.clone().sent(None)).await.unwrap();
        answers.put(&advice.clone().sent(None).shown(advised)).await.unwrap();
        answers.put(&blank.clone().refused()).await.unwrap();

        let undelivered = answers.undelivered(john).await.unwrap();
        let recent = answers.recent(john, 10).await.unwrap();

        let undelivered =
            undelivered.iter().map(|answer| (answer.text(), answer.showings())).collect::<Vec<_>>();
        let recent = recent
            .iter()
            .map(|answer| (answer.text(), answer.reaction(), answer.delivery()))
            .collect::<Vec<_>>();
        assert_eq!(
            undelivered,
            [
                ("Grey it is", &[][..]),
                ("Two are worth it", &[listing][..])
            ]
        );
        assert_eq!(
            recent,
            [
                (
                    "Which colour?",
                    None,
                    Delivery::Sent(Some(message(222, john, 1)))
                ),
                ("Grey it is", None, Delivery::Unsent),
                ("", Some(Reaction::Glad), Delivery::Sent(None)),
                ("Two are worth it", None, Delivery::Sent(None)),
                (" ", None, Delivery::Refused),
            ]
        );
    }
}
