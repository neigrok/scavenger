use async_trait::async_trait;
use broker_actions::repositories::{FinderRepository, Page};
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::finder::{Finder, FinderState, Profile};
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgFinderRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
struct FinderRow {
    id: String,
    title: String,
    description: Option<String>,
    registered_at: OffsetDateTime,
    state: String,
}

impl FinderRow {
    fn into_finder(self) -> Result<Finder, StoreError> {
        let state = match self.state.as_str() {
            "registered" => FinderState::Registered,
            "unregistered" => FinderState::Unregistered,
            _ => {
                return Err(StoreError::Unreadable {
                    kind: "finder state",
                    value: self.state,
                });
            }
        };

        let profile =
            Profile::new(self.title, self.description).map_err(|error| StoreError::Unreadable {
                kind: "finder profile",
                value: error.to_string(),
            })?;

        Ok(Finder::new(
            ClientId::new(self.id),
            profile,
            self.registered_at,
            state,
        ))
    }
}

impl PgFinderRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn insert(&self, finder: &Finder) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "INSERT INTO finders (id, title, description, registered_at, state) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(finder.id().as_str())
        .bind(finder.profile().title())
        .bind(finder.profile().description())
        .bind(finder.registered_at())
        .bind(state_name(finder.state()))
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update(&self, finder: &Finder) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("UPDATE finders SET title = $2, description = $3, state = $4 WHERE id = $1")
            .bind(finder.id().as_str())
            .bind(finder.profile().title())
            .bind(finder.profile().description())
            .bind(state_name(finder.state()))
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[async_trait]
impl FinderRepository for PgFinderRepository {
    async fn find(&self, id: &ClientId) -> Result<Option<Finder>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let row: Option<FinderRow> = sqlx::query_as(
            "SELECT id, title, description, registered_at, state FROM finders WHERE id = $1",
        )
        .bind(id.as_str())
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        row.map(FinderRow::into_finder).transpose()
    }

    async fn list(
        &self,
        state: Option<FinderState>,
        page: Page,
    ) -> Result<Vec<Finder>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<FinderRow> = sqlx::query_as(
            "SELECT id, title, description, registered_at, state FROM finders \
             WHERE ($1::text IS NULL OR state = $1) \
             ORDER BY registered_at, id OFFSET $2 LIMIT $3",
        )
        .bind(state.map(state_name))
        .bind(page.offset() as i64)
        .bind(page.limit() as i64)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(FinderRow::into_finder).collect()
    }
}

fn state_name(state: FinderState) -> &'static str {
    match state {
        FinderState::Registered => "registered",
        FinderState::Unregistered => "unregistered",
    }
}
