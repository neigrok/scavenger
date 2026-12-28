mod query;

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use counterparty::taking::answers::{Answers, AnswersError};
use counterparty::taking::broker::OrderId;
use counterparty_domain::answer::Answer;
use dubizzle_domain::query::Query;
use llm::remembered_answers::RememberedAnswers;
use log::LevelFilter;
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

// the answers the counterparty gave, in its own SQLite file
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
                    query: stored.into_query().map_err(unread)?,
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
    use dubizzle_domain::car::{
        Body, Bounds, CarFilters, Choices, Fuel, Seller, Specs, Transmission,
    };
    use dubizzle_domain::listing::Aed;
    use dubizzle_domain::search::{Emirate, Search, Section};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    #[tokio::test]
    async fn a_yes_is_kept_with_its_searches_and_the_first_answer_stands() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("dubizzle.db")).await.unwrap();
        let order = OrderId::new(Uuid::from_u128(1));

        let yes = Answer::Yes {
            query: Query::Listings {
                searches: vec![
                    Search::new(
                        Section::Motors,
                        "toyota corolla",
                        Some(Aed::new(40000)),
                        Some(Emirate::Dubai),
                    ),
                    Search::new(Section::Motors, "", None, None).with_car(
                        CarFilters::any()
                            .with_bodies(Choices::new(&[Body::Sedan, Body::Hatchback]))
                            .with_years(Bounds::new(Some(2020), None).unwrap())
                            .with_kilometres(Bounds::new(None, Some(90000)).unwrap())
                            .with_specs(Choices::new(&[Specs::Gcc]))
                            .with_transmissions(Choices::new(&[Transmission::Manual]))
                            .with_fuels(Choices::new(&[Fuel::PlugInHybrid]))
                            .with_sellers(Choices::new(&[Seller::Owner])),
                    ),
                ],
                hot_until: datetime!(2026-12-15 10:00 UTC),
            },
            reason: "Watching Dubizzle for a Toyota Corolla.".to_owned(),
        };
        let no = Answer::No {
            reason: "Another reason.".to_owned(),
        };

        store.keep(order, &yes).await.unwrap();
        store.keep(order, &no).await.unwrap();

        assert_eq!(store.kept(order).await.unwrap(), Some(yes));
    }

    #[tokio::test]
    async fn a_market_is_kept_with_what_it_cant_check() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("dubizzle.db")).await.unwrap();
        let order = OrderId::new(Uuid::from_u128(2));

        let market = Answer::Yes {
            query: Query::Market {
                searches: vec![Search::new(
                    Section::Motors,
                    "tesla model 3",
                    None,
                    Some(Emirate::Dubai),
                )],
                not_checked: vec!["the year".to_owned()],
            },
            reason: "Telling the market of a Tesla Model 3.".to_owned(),
        };

        store.keep(order, &market).await.unwrap();

        assert_eq!(store.kept(order).await.unwrap(), Some(market));
    }
}
