use std::collections::HashMap;

use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::order::{Answer, Answered, Looked, Offer, OrderId, Reason};
use sqlx::types::Uuid;
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;
use crate::slot_repository::PgSlotRepository;

pub struct PgOfferRepository {
    transaction: PgTransaction,
    slots: PgSlotRepository,
}

#[derive(sqlx::FromRow)]
pub struct OfferRow {
    order_id: Uuid,
    counterparty: String,
    offered_at: OffsetDateTime,
    answer: Option<String>,
    reason: Option<String>,
    answered_at: Option<OffsetDateTime>,
    looked_at: Option<OffsetDateTime>,
    missed: Option<String>,
}

impl TryFrom<OfferRow> for Offer {
    type Error = StoreError;

    fn try_from(row: OfferRow) -> Result<Self, StoreError> {
        let answered = match (row.answer, row.answered_at) {
            (Some(answer), Some(at)) => {
                let Some(answer) = Answer::from_name(&answer) else {
                    return Err(StoreError::Unreadable {
                        kind: "answer",
                        value: answer,
                    });
                };
                Some(Answered::new(answer, row.reason.map(Reason::new), at))
            }
            (None, None) => None,
            (answer @ Some(_), None) | (answer @ None, Some(_)) => {
                return Err(StoreError::Unreadable {
                    kind: "answer with its time",
                    value: format!("{answer:?} at {:?}", row.answered_at),
                });
            }
        };

        let looked = match (row.looked_at, row.missed) {
            (Some(at), missed) => Some(Looked::new(missed.map(Reason::new), at)),
            (None, None) => None,
            (None, Some(missed)) => {
                return Err(StoreError::Unreadable {
                    kind: "look with its time",
                    value: format!("{missed:?} at no time"),
                });
            }
        };

        Ok(Offer::new(
            OrderId::new(row.order_id),
            ClientId::new(row.counterparty),
            row.offered_at,
            answered,
        )
        .with_looked(looked))
    }
}

impl PgOfferRepository {
    pub fn new(transaction: PgTransaction, slots: PgSlotRepository) -> Self {
        Self { transaction, slots }
    }

    pub async fn insert(&self, offer: &Offer) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("INSERT INTO offers (order_id, counterparty, offered_at) VALUES ($1, $2, $3)")
            .bind(offer.order_id().value())
            .bind(offer.counterparty().as_str())
            .bind(offer.offered_at())
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update(&self, offer: &Offer) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let answered = offer.answered();
        let looked = offer.looked();
        sqlx::query(
            "UPDATE offers \
             SET answer = $3, reason = $4, answered_at = $5, looked_at = $6, missed = $7 \
             WHERE order_id = $1 AND counterparty = $2",
        )
        .bind(offer.order_id().value())
        .bind(offer.counterparty().as_str())
        .bind(answered.map(|answered| answered.answer().name()))
        .bind(answered.and_then(Answered::reason).map(Reason::as_str))
        .bind(answered.map(Answered::at))
        .bind(looked.map(Looked::at))
        .bind(looked.and_then(Looked::missed).map(Reason::as_str))
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn list_by_orders(
        &self,
        order_ids: &[OrderId],
    ) -> Result<HashMap<OrderId, Vec<Offer>>, StoreError> {
        let rows: Vec<OfferRow> = {
            let mut transaction = self.transaction.lock().await?;
            let ids: Vec<Uuid> = order_ids.iter().map(|id| id.value()).collect();
            sqlx::query_as(
                "SELECT order_id, counterparty, offered_at, answer, reason, answered_at, looked_at, missed \
                 FROM offers WHERE order_id = ANY($1) ORDER BY position",
            )
            .bind(ids)
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?
        };
        let slot_counts = self.slots.count_by_holders(order_ids).await?;

        let mut offers: HashMap<OrderId, Vec<Offer>> = HashMap::new();
        for row in rows {
            let offer = Offer::try_from(row)?;
            let holder = (offer.order_id(), offer.counterparty().clone());
            let counts = slot_counts.get(&holder).copied().unwrap_or_default();

            let offer = offer.with_slot_counts(counts.findings, counts.open);
            offers.entry(offer.order_id()).or_default().push(offer);
        }

        Ok(offers)
    }
}
