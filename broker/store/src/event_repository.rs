use async_trait::async_trait;
use broker_actions::repositories::{EventRepository, StoredEvent};
use broker_actions::store::StoreError;
use broker_domain::event::{EventKind, Seq};
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgEventRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
struct EventRow {
    seq: i64,
    kind: String,
    at: OffsetDateTime,
    data: String,
}

impl PgEventRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn append(
        &self,
        seq: Seq,
        kind: EventKind,
        at: OffsetDateTime,
        data: &str,
    ) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("INSERT INTO events (seq, type, at, data) VALUES ($1, $2, $3, $4::json)")
            .bind(seq.value() as i64)
            .bind(kind.name())
            .bind(at)
            .bind(data)
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn latest_at(&self) -> Result<Option<OffsetDateTime>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let latest: Option<(OffsetDateTime,)> =
            sqlx::query_as("SELECT at FROM events ORDER BY seq DESC LIMIT 1")
                .fetch_optional(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?;

        Ok(latest.map(|(at,)| at))
    }
}

#[async_trait]
impl EventRepository for PgEventRepository {
    async fn list_after(
        &self,
        after: Seq,
        kinds: &[EventKind],
        limit: u64,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let kind_names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<EventRow> = sqlx::query_as(
            "SELECT seq, type AS kind, at, data::text AS data FROM events \
             WHERE seq > $1 AND (cardinality($2::text[]) = 0 OR type = ANY($2)) \
             ORDER BY seq LIMIT $3",
        )
        .bind(after.value() as i64)
        .bind(&kind_names)
        .bind(limit as i64)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter()
            .map(|row| {
                let Some(kind) = EventKind::from_name(&row.kind) else {
                    return Err(StoreError::Unreadable {
                        kind: "event type",
                        value: row.kind,
                    });
                };

                Ok(StoredEvent::new(
                    Seq::new(row.seq as u64),
                    kind,
                    row.at,
                    row.data,
                ))
            })
            .collect()
    }
}
