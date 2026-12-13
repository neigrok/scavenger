use async_trait::async_trait;
use finder::answers::{Answers, AnswersError};
use finder::broker::OrderId;
use finder_domain::answer::Answer;
use sqlx::SqlitePool;
use telegram_actions::repositories::StoreError;
use telegram_domain::query::Query;
use time::OffsetDateTime;

use crate::json::QueryJson;

pub struct AnswerStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct AnswerRow {
    verdict: String,
    reason: String,
    query: Option<String>,
}

impl AnswerRow {
    fn into_answer(self) -> Result<Answer<Query>, StoreError> {
        let unreadable = |reason: String| StoreError::new("read an answer", &reason);

        match (self.verdict.as_str(), self.query) {
            ("yes", Some(query)) => {
                let query = serde_json::from_str::<QueryJson>(&query)
                    .map_err(|error| unreadable(error.to_string()))?;

                Ok(Answer::Yes {
                    query: query.into_query()?,
                    reason: self.reason,
                })
            }
            ("no", None) => Ok(Answer::No {
                reason: self.reason,
            }),
            (verdict, query) => Err(unreadable(format!(
                "a verdict of \"{verdict}\" {} a query",
                match query {
                    Some(_) => "with",
                    None => "without",
                }
            ))),
        }
    }
}

impl AnswerStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Answers<Query> for AnswerStore {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<Query>>, AnswersError> {
        let row = sqlx::query_as::<_, AnswerRow>(
            "SELECT verdict, reason, query FROM answers WHERE order_id = ?",
        )
        .bind(order.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find an answer", &error.to_string()))?;

        let kept = row.map(AnswerRow::into_answer).transpose()?;

        Ok(kept)
    }

    async fn keep(&self, order: OrderId, answer: &Answer<Query>) -> Result<(), AnswersError> {
        let failed = |reason: String| StoreError::new("keep an answer", &reason);

        let (verdict, query) = match answer {
            Answer::Yes { query, .. } => {
                let query = serde_json::to_string(&QueryJson::from(query))
                    .map_err(|error| failed(error.to_string()))?;

                ("yes", Some(query))
            }
            Answer::No { .. } => ("no", None),
        };

        sqlx::query(
            "INSERT INTO answers (order_id, verdict, reason, query, kept_at) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (order_id) DO NOTHING",
        )
        .bind(order.to_string())
        .bind(verdict)
        .bind(answer.reason())
        .bind(query)
        .bind(OffsetDateTime::now_utc().unix_timestamp())
        .execute(&self.pool)
        .await
        .map_err(|error| failed(error.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use telegram_domain::category::Category;
    use telegram_domain::money::{Currency, Price};
    use telegram_domain::query::{Phrase, Query};
    use uuid::Uuid;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_yes_keeps_its_query_and_the_first_answer_stands() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("telegram.db")).await.unwrap();
        let answers = database.answers();
        let order = OrderId::new(Uuid::from_u128(1));

        let query = Query::new(
            BTreeSet::from([Category::Furniture, Category::HomeDecor]),
            vec![Phrase::new("corner sofa")],
            Some(Price::new(500, Currency::new("AED").unwrap())),
        );
        let yes = Answer::Yes {
            query,
            reason: "Watching @fleamarket for sofas.".to_owned(),
        };
        let no = Answer::No {
            reason: "Another reason".to_owned(),
        };

        answers.keep(order, &yes).await.unwrap();
        answers.keep(order, &no).await.unwrap();

        assert_eq!(answers.kept(order).await.unwrap(), Some(yes));
    }
}
