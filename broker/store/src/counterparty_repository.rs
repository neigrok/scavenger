use async_trait::async_trait;
use broker_actions::repositories::{CounterpartyRepository, Listed, Page};
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::counterparty::{Counterparty, CounterpartyState, Profile};
use sqlx::{Postgres, QueryBuilder};
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgCounterpartyRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
pub struct CounterpartyRow {
    id: String,
    title: String,
    description: Option<String>,
    registered_at: OffsetDateTime,
    state: String,
}

impl TryFrom<CounterpartyRow> for Counterparty {
    type Error = StoreError;

    fn try_from(row: CounterpartyRow) -> Result<Self, StoreError> {
        let Some(state) = CounterpartyState::from_name(&row.state) else {
            return Err(StoreError::Unreadable {
                kind: "counterparty state",
                value: row.state,
            });
        };

        Ok(Counterparty::new(
            ClientId::new(row.id),
            Profile::new(row.title, row.description),
            row.registered_at,
            state,
        ))
    }
}

impl PgCounterpartyRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn insert(&self, counterparty: &Counterparty) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "INSERT INTO counterparties (id, title, description, registered_at, state) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(counterparty.id().as_str())
        .bind(counterparty.profile().title())
        .bind(counterparty.profile().description())
        .bind(counterparty.registered_at())
        .bind(counterparty.state().name())
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update(&self, counterparty: &Counterparty) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "UPDATE counterparties SET title = $2, description = $3, state = $4 WHERE id = $1",
        )
        .bind(counterparty.id().as_str())
        .bind(counterparty.profile().title())
        .bind(counterparty.profile().description())
        .bind(counterparty.state().name())
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

fn matching_counterparties(
    select: &'static str,
    state: Option<CounterpartyState>,
) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(select);
    if let Some(state) = state {
        query.push(" WHERE state = ").push_bind(state.name());
    }

    query
}

#[async_trait]
impl CounterpartyRepository for PgCounterpartyRepository {
    async fn find(&self, id: &ClientId) -> Result<Option<Counterparty>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let row: Option<CounterpartyRow> = sqlx::query_as(
            "SELECT id, title, description, registered_at, state FROM counterparties WHERE id = $1",
        )
        .bind(id.as_str())
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        row.map(Counterparty::try_from).transpose()
    }

    async fn list(
        &self,
        state: Option<CounterpartyState>,
        page: Page,
    ) -> Result<Listed<Counterparty>, StoreError> {
        let mut listed = matching_counterparties(
            "SELECT id, title, description, registered_at, state FROM counterparties",
            state,
        );
        listed.push(" ORDER BY position OFFSET ").push_bind(page.offset() as i64);
        listed.push(" LIMIT ").push_bind(page.limit() as i64);
        let mut counted = matching_counterparties("SELECT count(*) FROM counterparties", state);

        let mut transaction = self.transaction.lock().await?;
        let rows: Vec<CounterpartyRow> = listed
            .build_query_as()
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;
        let total: i64 = counted
            .build_query_scalar()
            .fetch_one(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        let counterparties =
            rows.into_iter().map(Counterparty::try_from).collect::<Result<Vec<_>, _>>()?;

        Ok(Listed::new(counterparties, total as u64))
    }

    async fn all(&self) -> Result<Vec<Counterparty>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<CounterpartyRow> = sqlx::query_as(
            "SELECT id, title, description, registered_at, state FROM counterparties ORDER BY position",
        )
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(Counterparty::try_from).collect()
    }
}
