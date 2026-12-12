use std::collections::HashMap;

use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, Reservation};
use sqlx::types::Uuid;
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgSlotRepository {
    transaction: PgTransaction,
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
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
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

    pub async fn expire_open(
        &self,
        order_id: OrderId,
        at: OffsetDateTime,
    ) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "UPDATE slots SET state = 'expired', closed_at = $2 WHERE order_id = $1 AND state = 'open'",
        )
        .bind(order_id.value())
        .bind(at)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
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
