use async_trait::async_trait;
use broker_actions::repositories::{EVENT_PAGE_BYTES, EventRepository, ListedEvents, StoredEvent};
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
    candidates: i64,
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

        sqlx::query(
            "INSERT INTO events (seq, type, at, data, size) VALUES ($1, $2, $3, $4::json, octet_length($4))",
        )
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
    ) -> Result<ListedEvents, StoreError> {
        let kind_names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<EventRow> = sqlx::query_as(
            "WITH candidates AS ( \
                 SELECT seq, size FROM events \
                 WHERE seq > $1 AND (cardinality($2::text[]) = 0 OR type = ANY($2)) \
                 ORDER BY seq LIMIT $3), \
             page AS ( \
                 SELECT seq, \
                     sum(size) OVER (ORDER BY seq ROWS UNBOUNDED PRECEDING) - size AS before, \
                     count(*) OVER () AS candidates \
                 FROM candidates) \
             SELECT events.seq, events.type AS kind, events.at, events.data::text AS data, \
                 page.candidates \
             FROM events JOIN page USING (seq) \
             WHERE page.before < $4 \
             ORDER BY events.seq",
        )
        .bind(after.value() as i64)
        .bind(&kind_names)
        .bind(limit as i64)
        .bind(EVENT_PAGE_BYTES as i64)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        let candidates = rows.first().map_or(0, |row| row.candidates as u64);
        let cut = candidates == limit || (rows.len() as u64) < candidates;

        let events = rows
            .into_iter()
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
            .collect::<Result<Vec<_>, _>>()?;

        Ok(ListedEvents::new(events, cut))
    }
}
