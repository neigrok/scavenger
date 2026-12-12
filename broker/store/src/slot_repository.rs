use std::collections::HashMap;

use async_trait::async_trait;
use broker_actions::repositories::SlotRepository;
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::event::Seq;
use broker_domain::order::{OrderId, Reservation, ReservationId, SlotNumber};
use broker_domain::slot::{Envelope, Slot, SlotEnd, SlotFile, SlotState};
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
    observed_at: Option<OffsetDateTime>,
    title: Option<String>,
    url: Option<String>,
    #[sqlx(rename = "ref")]
    reference: Option<String>,
    posted_seq: Option<i64>,
}

impl SlotRow {
    fn into_slot(
        self,
        order_id: OrderId,
        n: SlotNumber,
        files: Vec<SlotFile>,
    ) -> Result<Slot, StoreError> {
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
                envelope: Envelope::new(observed_at, title, self.url, self.reference),
                posted_seq: Seq::new(posted_seq),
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

        let envelope = slot.envelope();
        sqlx::query(
            "UPDATE slots SET state = $3, closed_at = $4, observed_at = $5, title = $6, url = $7, \
             ref = $8, posted_seq = $9 WHERE order_id = $1 AND n = $2",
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
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;
        drop(transaction);

        self.files.update_roles(slot.files()).await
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
            "SELECT holder, reservation, state, reserved_at, closed_at, observed_at, title, url, ref, \
             posted_seq FROM slots WHERE order_id = $1 AND n = $2",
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

        let files = self.files.list_kept(order_id, n).await?;
        Ok(Some(row.into_slot(order_id, n, files)?))
    }
}
