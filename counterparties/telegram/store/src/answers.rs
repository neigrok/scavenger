use async_trait::async_trait;
use counterparty::taking::answers::{Answers, AnswersError};
use counterparty::taking::broker::OrderId;
use counterparty_domain::answer::Answer;
use sqlx::SqlitePool;
use telegram_actions::repositories::StoreError;
use telegram_domain::query::Asked;
use time::OffsetDateTime;

use crate::json::AskedJson;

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
    fn into_answer(self) -> Result<Answer<Asked>, StoreError> {
        let unreadable = |reason: String| StoreError::new("read an answer", &reason);

        match (self.verdict.as_str(), self.query) {
            ("yes", Some(query)) => {
                let asked = serde_json::from_str::<AskedJson>(&query)
                    .map_err(|error| unreadable(error.to_string()))?;

                Ok(Answer::Yes {
                    query: asked.into_asked()?,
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
impl Answers<Asked> for AnswerStore {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<Asked>>, AnswersError> {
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

    async fn keep(&self, order: OrderId, answer: &Answer<Asked>) -> Result<(), AnswersError> {
        let failed = |reason: String| StoreError::new("keep an answer", &reason);

        let (verdict, query) = match answer {
            Answer::Yes { query, .. } => {
                let query = serde_json::to_string(&AskedJson::from(query))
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
    async fn a_yes_keeps_what_it_was_asked_and_the_first_answer_stands() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("telegram.db")).await.unwrap();
        let answers = database.answers();
        let posts_order = OrderId::new(Uuid::from_u128(1));
        let market_order = OrderId::new(Uuid::from_u128(2));
        let older_order = OrderId::new(Uuid::from_u128(3));

        let sofas = Query::new(
            BTreeSet::from([Category::Furniture, Category::HomeDecor]),
            vec![Phrase::new("corner sofa")],
            Some(Price::new(500, Currency::new("AED").unwrap())),
        );
        let posts = Answer::Yes {
            query: Asked::Posts(sofas.clone()),
            reason: "Watching @fleamarket for sofas.".to_owned(),
        };
        let market = Answer::Yes {
            query: Asked::Market {
                query: sofas.clone().without_max_price(),
                not_checked: vec!["the fabric".to_owned()],
            },
            reason: "Telling the market of sofas.".to_owned(),
        };
        let no = Answer::No {
            reason: "Another reason".to_owned(),
        };

        answers.keep(posts_order, &posts).await.unwrap();
        answers.keep(posts_order, &no).await.unwrap();
        answers.keep(market_order, &market).await.unwrap();

        sqlx::query(
            "INSERT INTO answers (order_id, verdict, reason, query, kept_at) VALUES (?, 'yes', 'Kept before', ?, 0)",
        )
        .bind(older_order.to_string())
        .bind(r#"{"categories":["furniture","home-decor"],"phrases":["corner sofa"],"max_price":{"amount":500,"currency":"AED"}}"#)
        .execute(&database.pool)
        .await
        .unwrap();

        assert_eq!(answers.kept(posts_order).await.unwrap(), Some(posts));
        assert_eq!(answers.kept(market_order).await.unwrap(), Some(market));
        assert_eq!(
            answers.kept(older_order).await.unwrap(),
            Some(Answer::Yes {
                query: Asked::Posts(sofas),
                reason: "Kept before".to_owned(),
            })
        );
    }
}
