use std::collections::HashMap;

use async_trait::async_trait;
use broker_actions::repositories::SlotRepository;
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, Reservation, ReservationId, SlotNumber};
use broker_domain::slot::{Slot, SlotEnd, SlotState};
use sqlx::types::Uuid;
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;
use crate::slot_file_repository::PgSlotFileRepository;

pub struct PgSlotRepository {
    transaction: PgTransaction,
    files: PgSlotFileRepository,
}

#[derive(sqlx::FromRow)]
struct SlotRow {
    holder: String,
    reservation: Uuid,
    state: String,
    reserved_at: OffsetDateTime,
    closed_at: Option<OffsetDateTime>,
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
        .bind(reservation.finder().as_str())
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

        let end = slot.end();
        sqlx::query("UPDATE slots SET state = $3, closed_at = $4 WHERE order_id = $1 AND n = $2")
            .bind(slot.order_id().value())
            .bind(slot.n().value() as i64)
            .bind(slot.state().name())
            .bind(end.map(SlotEnd::at))
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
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

#[async_trait]
impl SlotRepository for PgSlotRepository {
    async fn find(&self, order_id: OrderId, n: SlotNumber) -> Result<Option<Slot>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let row: Option<SlotRow> = sqlx::query_as(
            "SELECT holder, reservation, state, reserved_at, closed_at FROM slots \
             WHERE order_id = $1 AND n = $2",
        )
        .bind(order_id.value())
        .bind(n.value() as i64)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;
        drop(transaction);

        let Some(row) = row else {
            return Ok(None);
        };

        let Some(state) = SlotState::from_name(&row.state) else {
            return Err(StoreError::Unreadable {
                kind: "slot state",
                value: row.state,
            });
        };
        let end = row.closed_at.and_then(|closed_at| SlotEnd::new(state, closed_at));

        let files = self.files.list_kept(order_id, n).await?;
        Ok(Some(Slot::new(
            order_id,
            n,
            ClientId::new(row.holder),
            ReservationId::new(row.reservation),
            row.reserved_at,
            end,
            files,
        )))
    }
}
