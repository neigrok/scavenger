mod query;

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use counterparty::taking::answers::{Answers, AnswersError};
use counterparty::taking::broker::OrderId;
use counterparty_domain::answer::Answer;
use llm::remembered_answers::RememberedAnswers;
use log::LevelFilter;
use sqlx::ConnectOptions;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use used_cars_domain::query::CarQuery;

use crate::store::query::Query;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the answers' database {} can't be opened: {reason}", .path.display())]
    Open { path: PathBuf, reason: String },
}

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
impl Answers<CarQuery> for Store {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<CarQuery>>, AnswersError> {
        let row: Option<(String, String, Option<String>)> =
            sqlx::query_as("SELECT verdict, reason, query FROM answers WHERE order_id = ?")
                .bind(order.value().to_string())
                .fetch_optional(&self.pool)
                .await
                .map_err(kept_error)?;

        let Some((verdict, reason, query)) = row else {
            return Ok(None);
        };

        match verdict.as_str() {
            "yes" => {
                let query = query.ok_or_else(|| AnswersError::new("a yes without its query"))?;
                let query: Query = serde_json::from_str(&query)
                    .map_err(|error| AnswersError::new(&error.to_string()))?;

                Ok(Some(Answer::Yes {
                    query: query.into_query().map_err(|reason| AnswersError::new(&reason))?,
                    reason,
                }))
            }
            "no" => Ok(Some(Answer::No { reason })),
            other => Err(AnswersError::new(&format!("a verdict of {other}"))),
        }
    }

    async fn keep(&self, order: OrderId, answer: &Answer<CarQuery>) -> Result<(), AnswersError> {
        let (verdict, reason, query) = match answer {
            Answer::Yes { query, reason } => (
                "yes",
                reason,
                Some(
                    serde_json::to_string(&Query::of(query))
                        .map_err(|error| AnswersError::new(&error.to_string()))?,
                ),
            ),
            Answer::No { reason } => ("no", reason, None),
        };

        let at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|error| AnswersError::new(&error.to_string()))?;

        sqlx::query(
            "INSERT INTO answers (order_id, verdict, reason, query, read_at) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (order_id) DO NOTHING",
        )
        .bind(order.value().to_string())
        .bind(verdict)
        .bind(reason)
        .bind(query)
        .bind(at)
        .execute(&self.pool)
        .await
        .map_err(kept_error)?;

        Ok(())
    }
}

fn kept_error(error: sqlx::Error) -> AnswersError {
    AnswersError::new(&error.to_string())
}

#[cfg(test)]
mod tests {
    use used_cars_domain::ad::Aed;
    use used_cars_domain::catalogue::{CitySlug, MakeSlug, ModelSlug};
    use used_cars_domain::query::{Alternative, Bounds, CarQuery, ModelChoice};
    use used_cars_domain::reading::Reading;

    use super::*;

    async fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("answers.sqlite");
        let store = Store::open(&path).await.unwrap();

        (dir, store)
    }

    fn order() -> OrderId {
        OrderId::new(uuid::Uuid::from_u128(1))
    }

    fn query() -> CarQuery {
        CarQuery::new(vec![Alternative::new(
            vec![CitySlug::new("dubai").unwrap()],
            vec![ModelChoice::new(
                MakeSlug::new("toyota").unwrap(),
                Some(ModelSlug::new("camry").unwrap()),
            )],
            Vec::new(),
            Bounds::new(None, None),
            Bounds::new(None, None),
            Bounds::new(None, Some(Aed::new(55000))),
            None,
        )])
    }

    #[tokio::test]
    async fn an_answer_is_kept_and_read_back() {
        let (_dir, store) = store().await;
        let answer = Reading::search(vec![query().alternatives()[0].clone()], vec![])
            .answer(None, &catalogue());

        store.keep(order(), &answer).await.unwrap();

        let kept = store.kept(order()).await.unwrap().unwrap();

        assert_eq!(kept.reason(), answer.reason());
        assert_eq!(
            kept.query().map(|query| query.alternatives().len()),
            Some(1)
        );
    }

    #[tokio::test]
    async fn the_first_answer_kept_stands() {
        let (_dir, store) = store().await;
        let first = Answer::No {
            reason: "no use cars here".to_owned(),
        };

        store.keep(order(), &first).await.unwrap();
        store
            .keep(
                order(),
                &Answer::No {
                    reason: "another reason".to_owned(),
                },
            )
            .await
            .unwrap();

        assert_eq!(
            store.kept(order()).await.unwrap().unwrap().reason(),
            "no use cars here"
        );
    }

    fn catalogue() -> used_cars_domain::catalogue::Catalogue {
        use std::collections::BTreeMap;

        use used_cars_domain::catalogue::{BodySlug, Catalogue, Make};

        Catalogue::new(
            used_cars_domain::market::Market::new("CarSwitch", "carswitch.com", "condition"),
            BTreeMap::from([(CitySlug::new("dubai").unwrap(), "Dubai".to_owned())]),
            BTreeMap::from([(
                MakeSlug::new("toyota").unwrap(),
                Make::new(
                    "Toyota".to_owned(),
                    BTreeMap::from([(ModelSlug::new("camry").unwrap(), "Camry".to_owned())]),
                ),
            )]),
            BTreeMap::from([(BodySlug::new("suv").unwrap(), "SUV".to_owned())]),
        )
    }
}
