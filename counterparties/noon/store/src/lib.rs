mod query;

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use counterparty::taking::answers::{Answers, AnswersError};
use counterparty::taking::broker::OrderId;
use counterparty_domain::answer::Answer;
use llm::remembered_answers::RememberedAnswers;
use log::LevelFilter;
use noon_domain::search::Query;
use sqlx::ConnectOptions;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::query::StoredQuery;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the answers' database {} can't be opened: {reason}", .path.display())]
    Open { path: PathBuf, reason: String },
}

// the answers the counterparty gave, and the model's answers it remembers, in its own SQLite file
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let unopened = |reason: String| StoreError::Open {
            path: path.to_path_buf(),
            reason,
        };

        // a statement earns a warning once it is slow enough to hold up all that waits on it
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .log_slow_statements(LevelFilter::Warn, Duration::from_secs(10));

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(|error| unopened(error.to_string()))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|error| unopened(error.to_string()))?;

        Ok(Self { pool })
    }

    pub fn remembered_answers(&self, model: &str) -> RememberedAnswers {
        RememberedAnswers::new(self.pool.clone(), model)
    }
}

#[async_trait]
impl Answers<Query> for Store {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<Query>>, AnswersError> {
        let unread = |reason: String| {
            AnswersError::new(&format!(
                "the answer to order {order} can't be read: {reason}"
            ))
        };

        let row: Option<(String, String, Option<String>)> =
            sqlx::query_as("SELECT verdict, reason, query FROM answers WHERE order_id = ?")
                .bind(order.to_string())
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| unread(error.to_string()))?;

        let Some((verdict, reason, query)) = row else {
            return Ok(None);
        };

        match (verdict.as_str(), query) {
            ("yes", Some(query)) => {
                let stored = serde_json::from_str::<StoredQuery>(&query)
                    .map_err(|error| unread(error.to_string()))?;

                Ok(Some(Answer::Yes {
                    query: stored.into_query().map_err(|error| unread(error.to_string()))?,
                    reason,
                }))
            }
            ("no", None) => Ok(Some(Answer::No { reason })),
            (verdict, query) => Err(unread(format!(
                "a verdict of \"{verdict}\" {} a query",
                match query {
                    Some(_) => "with",
                    None => "without",
                }
            ))),
        }
    }

    async fn keep(&self, order: OrderId, answer: &Answer<Query>) -> Result<(), AnswersError> {
        let unkept = |reason: String| {
            AnswersError::new(&format!(
                "the answer to order {order} can't be kept: {reason}"
            ))
        };

        let (verdict, query) = match answer {
            Answer::Yes { query, .. } => {
                let stored = serde_json::to_string(&StoredQuery::new(query))
                    .map_err(|error| unkept(error.to_string()))?;

                ("yes", Some(stored))
            }
            Answer::No { .. } => ("no", None),
        };

        let kept_at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|error| unkept(error.to_string()))?;

        sqlx::query(
            "INSERT INTO answers (order_id, verdict, reason, query, kept_at) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (order_id) DO NOTHING",
        )
        .bind(order.to_string())
        .bind(verdict)
        .bind(answer.reason())
        .bind(query)
        .bind(kept_at)
        .execute(&self.pool)
        .await
        .map_err(|error| unkept(error.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use llm::Prompt;
    use llm::remembering::Memory;
    use noon_domain::price::Aed;
    use noon_domain::search::Search;
    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    #[tokio::test]
    async fn a_yes_is_kept_with_its_searches_and_the_first_answer_stands() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("noon.db")).await.unwrap();
        let order = OrderId::new(Uuid::from_u128(1));

        let yes = Answer::Yes {
            query: Query::new(vec![
                Search::new("office chair", Some(Aed::new(199, 95))),
                Search::new("table lamp", None),
            ]),
            reason: "Watching noon.com for an office chair.".to_owned(),
        };
        let no = Answer::No {
            reason: "Another reason.".to_owned(),
        };

        store.keep(order, &yes).await.unwrap();
        store.keep(order, &no).await.unwrap();

        assert_eq!(store.kept(order).await.unwrap(), Some(yes));
    }

    #[tokio::test]
    async fn the_models_answers_are_remembered_in_the_same_file() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("noon.db")).await.unwrap();
        let answers = store.remembered_answers("claude-opus-5-5 at high effort");
        let chair = Prompt::new(
            "read the order".to_owned(),
            "the reference".to_owned(),
            r#"{"want":"an office chair"}"#.to_owned(),
            json!({ "type": "object" }),
        )
        .digest();

        answers.remember(&chair, "the answer").await.unwrap();

        assert_eq!(
            answers.recall(&chair).await.unwrap(),
            Some("the answer".to_owned())
        );
    }
}
