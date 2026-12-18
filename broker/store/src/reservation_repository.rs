use async_trait::async_trait;
use broker_actions::repositories::ReservationRepository;
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, Reservation, ReservationId, SlotNumber};
use sqlx::types::Uuid;
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgReservationRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
pub struct ReservationRow {
    id: Uuid,
    order_id: Uuid,
    counterparty: String,
    first_slot: i64,
    count: i32,
    reserved_at: OffsetDateTime,
}

impl TryFrom<ReservationRow> for Reservation {
    type Error = StoreError;

    fn try_from(row: ReservationRow) -> Result<Self, StoreError> {
        let first = u64::try_from(row.first_slot);
        let count = u32::try_from(row.count);
        let (Ok(first), Ok(count)) = (first, count) else {
            return Err(StoreError::Unreadable {
                kind: "reservation's numbers",
                value: format!("{} from {}", row.count, row.first_slot),
            });
        };

        Ok(Reservation::new(
            ReservationId::new(row.id),
            OrderId::new(row.order_id),
            ClientId::new(row.counterparty),
            SlotNumber::new(first),
            count,
            row.reserved_at,
        ))
    }
}

impl PgReservationRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn insert(&self, reservation: &Reservation) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "INSERT INTO reservations (id, order_id, counterparty, first_slot, count, reserved_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(reservation.id().value())
        .bind(reservation.order_id().value())
        .bind(reservation.counterparty().as_str())
        .bind(reservation.first().value() as i64)
        .bind(reservation.count() as i32)
        .bind(reservation.reserved_at())
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[async_trait]
impl ReservationRepository for PgReservationRepository {
    async fn find(&self, id: ReservationId) -> Result<Option<Reservation>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let row: Option<ReservationRow> = sqlx::query_as(
            "SELECT id, order_id, counterparty, first_slot, count, reserved_at FROM reservations \
             WHERE id = $1",
        )
        .bind(id.value())
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        row.map(Reservation::try_from).transpose()
    }
}
