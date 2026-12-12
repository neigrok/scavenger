use async_trait::async_trait;
use broker_actions::repositories::{FinderRepository, Listed, Page};
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::finder::{Finder, FinderState, Profile};
use sqlx::{Postgres, QueryBuilder};
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgFinderRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
pub struct FinderRow {
    id: String,
    title: String,
    description: Option<String>,
    registered_at: OffsetDateTime,
    state: String,
}

impl TryFrom<FinderRow> for Finder {
    type Error = StoreError;

    fn try_from(row: FinderRow) -> Result<Self, StoreError> {
        let Some(state) = FinderState::from_name(&row.state) else {
            return Err(StoreError::Unreadable {
                kind: "finder state",
                value: row.state,
            });
        };

        Ok(Finder::new(
            ClientId::new(row.id),
            Profile::new(row.title, row.description),
            row.registered_at,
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
        .bind(finder.state().name())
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
            .bind(finder.state().name())
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

fn matching_finders(select: &'static str, state: Option<FinderState>) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(select);
    if let Some(state) = state {
        query.push(" WHERE state = ").push_bind(state.name());
    }

    query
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

        row.map(Finder::try_from).transpose()
    }

    async fn list(
        &self,
        state: Option<FinderState>,
        page: Page,
    ) -> Result<Listed<Finder>, StoreError> {
        let mut listed = matching_finders(
            "SELECT id, title, description, registered_at, state FROM finders",
            state,
        );
        listed.push(" ORDER BY position OFFSET ").push_bind(page.offset() as i64);
        listed.push(" LIMIT ").push_bind(page.limit() as i64);
        let mut counted = matching_finders("SELECT count(*) FROM finders", state);

        let mut transaction = self.transaction.lock().await?;
        let rows: Vec<FinderRow> = listed
            .build_query_as()
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;
        let total: i64 = counted
            .build_query_scalar()
            .fetch_one(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        let finders = rows.into_iter().map(Finder::try_from).collect::<Result<Vec<_>, _>>()?;

        Ok(Listed::new(finders, total as u64))
    }

    async fn all(&self) -> Result<Vec<Finder>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<FinderRow> = sqlx::query_as(
            "SELECT id, title, description, registered_at, state FROM finders ORDER BY position",
        )
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(Finder::try_from).collect()
    }
}
