use std::collections::HashMap;

use async_trait::async_trait;
use broker_actions::repositories::{FindingFilter, Listed, Page, SlotFilter, SlotRepository};
use broker_actions::store::StoreError;
use broker_domain::blob::{Fingerprint, Sha256};
use broker_domain::client::ClientId;
use broker_domain::event::Seq;
use broker_domain::order::{OrderId, Reservation, ReservationId, SlotNumber};
use broker_domain::schedule::ScheduleId;
use broker_domain::slot::{Envelope, Slot, SlotEnd, SlotFile, SlotState};
use sqlx::types::Uuid;
use sqlx::{Postgres, QueryBuilder};
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;
use crate::slot_file_repository::PgSlotFileRepository;

pub struct PgSlotRepository {
    transaction: PgTransaction,
    files: PgSlotFileRepository,
}

#[derive(sqlx::FromRow)]
struct SlotRow {
    order_id: Uuid,
    n: i64,
    holder: String,
    reservation: Uuid,
    state: String,
    reserved_at: OffsetDateTime,
    closed_at: Option<OffsetDateTime>,
    observed_at: Option<OffsetDateTime>,
    title: Option<String>,
    url: Option<String>,
    #[sqlx(rename = "ref")]
    reference: Option<String>,
    fingerprint: Option<String>,
    posted_seq: Option<i64>,
    series: Option<Uuid>,
}

impl SlotRow {
    fn key(&self) -> Result<(OrderId, SlotNumber), StoreError> {
        let Ok(n) = u64::try_from(self.n) else {
            return Err(StoreError::Unreadable {
                kind: "slot number",
                value: self.n.to_string(),
            });
        };

        Ok((OrderId::new(self.order_id), SlotNumber::new(n)))
    }

    fn into_slot(self, files: Vec<SlotFile>) -> Result<Slot, StoreError> {
        let (order_id, n) = self.key()?;
        let state = SlotState::from_name(&self.state);
        let posted_seq = self.posted_seq.map(u64::try_from);
        let end = match (
            state,
            self.closed_at,
            self.observed_at,
            self.title,
            posted_seq,
        ) {
            (Some(SlotState::Open), None, None, None, None) => None,
            (
                Some(SlotState::Ready),
                Some(at),
                Some(observed_at),
                Some(title),
                Some(Ok(posted_seq)),
            ) => Some(SlotEnd::Ready {
                at,
                envelope: Envelope::new(observed_at, title, self.url, self.reference)
                    .with_fingerprint(self.fingerprint.map(Sha256::new).map(Fingerprint::new)),
                posted_seq: Seq::new(posted_seq),
                series: self.series.map(ScheduleId::new),
            }),
            (Some(SlotState::Released), Some(at), None, None, None) => {
                Some(SlotEnd::Released { at })
            }
            (Some(SlotState::Expired), Some(at), None, None, None) => Some(SlotEnd::Expired { at }),
            (state, closed_at, observed_at, title, posted_seq) => {
                return Err(StoreError::Unreadable {
                    kind: "slot end",
                    value: format!(
                        "{state:?} closed at {closed_at:?}, observed at {observed_at:?}, titled {title:?}, \
                         posted as {posted_seq:?}"
                    ),
                });
            }
        };

        Ok(Slot::new(
            order_id,
            n,
            ClientId::new(self.holder),
            ReservationId::new(self.reservation),
            self.reserved_at,
            end,
            files,
        ))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotCounts {
    pub findings: u32,
    pub open: u32,
}

#[derive(sqlx::FromRow)]
struct SlotCountsRow {
    order_id: Uuid,
    holder: String,
    findings: i64,
    open: i64,
}

impl PgSlotRepository {
    pub fn new(transaction: PgTransaction, files: PgSlotFileRepository) -> Self {
        Self { transaction, files }
    }

    pub async fn insert_reserved(&self, reservation: &Reservation) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let first = reservation.first().value() as i64;
        let last = first + i64::from(reservation.count()) - 1;
        sqlx::query(
            "INSERT INTO slots (order_id, n, holder, reservation, state, reserved_at) \
             SELECT $1, n, $2, $3, 'open', $4 FROM generate_series($5::bigint, $6::bigint) AS n",
        )
        .bind(reservation.order_id().value())
        .bind(reservation.counterparty().as_str())
        .bind(reservation.id().value())
        .bind(reservation.reserved_at())
        .bind(first)
        .bind(last)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update(&self, slot: &Slot) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let envelope = slot.envelope();
        sqlx::query(
            "UPDATE slots SET state = $3, closed_at = $4, observed_at = $5, title = $6, url = $7, \
             ref = $8, posted_seq = $9, series = $10, fingerprint = $11 WHERE order_id = $1 AND n = $2",
        )
        .bind(slot.order_id().value())
        .bind(slot.n().value() as i64)
        .bind(slot.state().name())
        .bind(slot.end().map(SlotEnd::at))
        .bind(envelope.map(Envelope::observed_at))
        .bind(envelope.map(Envelope::title))
        .bind(envelope.and_then(Envelope::url))
        .bind(envelope.and_then(Envelope::reference))
        .bind(slot.posted_seq().map(|seq| seq.value() as i64))
        .bind(slot.posted_series().map(|series| series.value()))
        .bind(envelope.and_then(Envelope::fingerprint).map(Fingerprint::as_str))
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;
        drop(transaction);

        self.files.update_contents(slot.files()).await
    }

    pub async fn expire_open(
        &self,
        order_id: OrderId,
        at: OffsetDateTime,
    ) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let expired: Vec<i64> = sqlx::query_scalar(
            "UPDATE slots SET state = 'expired', closed_at = $2 WHERE order_id = $1 AND state = 'open' \
             RETURNING n",
        )
        .bind(order_id.value())
        .bind(at)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;
        drop(transaction);

        let expired: Vec<SlotNumber> =
            expired.into_iter().map(|n| SlotNumber::new(n as u64)).collect();
        self.files.discard_in_slots(order_id, &expired, at).await
    }

    pub async fn count_by_holders(
        &self,
        order_ids: &[OrderId],
    ) -> Result<HashMap<(OrderId, ClientId), SlotCounts>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let ids: Vec<Uuid> = order_ids.iter().map(|id| id.value()).collect();
        let rows: Vec<SlotCountsRow> = sqlx::query_as(
            "SELECT order_id, holder, count(*) FILTER (WHERE state = 'ready') AS findings, \
             count(*) FILTER (WHERE state = 'open') AS open FROM slots \
             WHERE order_id = ANY($1) GROUP BY order_id, holder",
        )
        .bind(ids)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        let mut counts = HashMap::new();
        for row in rows {
            let findings = u32::try_from(row.findings);
            let open = u32::try_from(row.open);
            let (Ok(findings), Ok(open)) = (findings, open) else {
                return Err(StoreError::Unreadable {
                    kind: "slot count",
                    value: format!("{} ready and {} open", row.findings, row.open),
                });
            };

            let holder = (OrderId::new(row.order_id), ClientId::new(row.holder));
            counts.insert(holder, SlotCounts { findings, open });
        }

        Ok(counts)
    }
}

const SLOT_COLUMNS: &str = "SELECT order_id, n, holder, reservation, state, reserved_at, closed_at, \
     observed_at, title, url, ref, fingerprint, posted_seq, series FROM slots";

pub(crate) fn findings_query(filter: &FindingFilter, page: Page) -> QueryBuilder<Postgres> {
    let mut query = matching_findings(SLOT_COLUMNS, filter);
    query.push(" ORDER BY posted_seq OFFSET ").push_bind(page.offset() as i64);
    query.push(" LIMIT ").push_bind(page.limit() as i64);

    query
}

fn matching_findings(select: &'static str, filter: &FindingFilter) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(select);
    query.push(" WHERE posted_seq IS NOT NULL");
    if let Some(order_id) = filter.order_id {
        query.push(" AND order_id = ").push_bind(order_id.value());
    }
    if let Some(series) = filter.series {
        query.push(" AND series = ").push_bind(series.value());
    }
    if let Some(counterparty) = &filter.counterparty {
        query.push(" AND holder = ").push_bind(counterparty.as_str().to_string());
    }
    if let Some(reference) = &filter.reference {
        query.push(" AND ref = ").push_bind(reference.clone());
    }

    query
}

fn matching_slots(
    select: &'static str,
    order_id: OrderId,
    filter: &SlotFilter,
) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(select);
    query.push(" WHERE order_id = ").push_bind(order_id.value());
    if let Some(states) = &filter.stored_states {
        let names: Vec<&str> = states.iter().map(|state| state.name()).collect();
        query.push(" AND state = ANY(").push_bind(names).push(")");
    }
    if let Some(holder) = &filter.holder {
        query.push(" AND holder = ").push_bind(holder.as_str().to_string());
    }

    query
}

impl PgSlotRepository {
    async fn listed(
        &self,
        mut listed: QueryBuilder<Postgres>,
        mut counted: QueryBuilder<Postgres>,
    ) -> Result<Listed<Slot>, StoreError> {
        let mut transaction = self.transaction.lock().await?;
        let rows: Vec<SlotRow> = listed
            .build_query_as()
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;
        let total: i64 = counted
            .build_query_scalar()
            .fetch_one(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;
        drop(transaction);

        let slots = self.with_files(rows).await?;

        Ok(Listed::new(slots, total as u64))
    }

    async fn with_files(&self, rows: Vec<SlotRow>) -> Result<Vec<Slot>, StoreError> {
        let keys = rows.iter().map(SlotRow::key).collect::<Result<Vec<_>, StoreError>>()?;
        let mut files = self.files.list_kept_by_slots(&keys).await?;

        rows.into_iter()
            .zip(keys)
            .map(|(row, key)| row.into_slot(files.remove(&key).unwrap_or_default()))
            .collect()
    }
}

#[async_trait]
impl SlotRepository for PgSlotRepository {
    async fn find(&self, order_id: OrderId, n: SlotNumber) -> Result<Option<Slot>, StoreError> {
        let rows: Vec<SlotRow> = {
            let mut transaction = self.transaction.lock().await?;
            QueryBuilder::new(SLOT_COLUMNS)
                .push(" WHERE order_id = ")
                .push_bind(order_id.value())
                .push(" AND n = ")
                .push_bind(n.value() as i64)
                .build_query_as()
                .fetch_all(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?
        };

        Ok(self.with_files(rows).await?.pop())
    }

    async fn list(
        &self,
        order_id: OrderId,
        filter: &SlotFilter,
        page: Page,
    ) -> Result<Listed<Slot>, StoreError> {
        let mut listed = matching_slots(SLOT_COLUMNS, order_id, filter);
        listed.push(" ORDER BY n OFFSET ").push_bind(page.offset() as i64);
        listed.push(" LIMIT ").push_bind(page.limit() as i64);
        let counted = matching_slots("SELECT count(*) FROM slots", order_id, filter);

        self.listed(listed, counted).await
    }

    async fn list_findings(
        &self,
        filter: &FindingFilter,
        page: Page,
    ) -> Result<Listed<Slot>, StoreError> {
        let listed = findings_query(filter, page);
        let counted = matching_findings("SELECT count(*) FROM slots", filter);

        self.listed(listed, counted).await
    }

    async fn find_known(
        &self,
        counterparty: &ClientId,
        fingerprint: &Fingerprint,
    ) -> Result<Option<Slot>, StoreError> {
        let rows: Vec<SlotRow> = {
            let mut transaction = self.transaction.lock().await?;
            QueryBuilder::new(SLOT_COLUMNS)
                .push(" WHERE holder = ")
                .push_bind(counterparty.as_str().to_string())
                .push(" AND fingerprint = ")
                .push_bind(fingerprint.as_str().to_string())
                .push(" ORDER BY posted_seq DESC LIMIT 1")
                .build_query_as()
                .fetch_all(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?
        };

        Ok(self.with_files(rows).await?.pop())
    }
}
