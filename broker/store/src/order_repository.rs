use async_trait::async_trait;
use broker_actions::repositories::{Listed, OrderFilter, OrderRepository, Page};
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::order::{
    Content, Offer, Order, OrderEnd, OrderId, OrderState, OrderTerms, SlotNumber,
};
use broker_domain::schedule::ScheduleId;
use sqlx::types::Uuid;
use sqlx::{Postgres, QueryBuilder};
use time::OffsetDateTime;

use crate::offer_repository::PgOfferRepository;
use crate::pg_transaction::PgTransaction;

pub struct PgOrderRepository {
    transaction: PgTransaction,
    offers: PgOfferRepository,
}

#[derive(sqlx::FromRow)]
pub struct OrderRow {
    id: Uuid,
    seeker: String,
    published_at: OffsetDateTime,
    active_until: OffsetDateTime,
    content: String,
    content_canonical: String,
    series: Option<Uuid>,
    ended: Option<String>,
    ended_at: Option<OffsetDateTime>,
    next_slot: i64,
}

impl OrderRow {
    pub fn into_order(self, offers: Vec<Offer>) -> Result<Order, StoreError> {
        let end = match (self.ended, self.ended_at) {
            (None, None) => None,
            (Some(ended), Some(at)) => {
                let end = OrderState::from_name(&ended).and_then(|state| OrderEnd::new(state, at));
                let Some(end) = end else {
                    return Err(StoreError::Unreadable {
                        kind: "order end",
                        value: ended,
                    });
                };
                Some(end)
            }
            (ended @ Some(_), None) | (ended @ None, Some(_)) => {
                return Err(StoreError::Unreadable {
                    kind: "order end with its time",
                    value: format!("{ended:?} at {:?}", self.ended_at),
                });
            }
        };

        let Ok(next_slot) = u64::try_from(self.next_slot) else {
            return Err(StoreError::Unreadable {
                kind: "next slot number",
                value: self.next_slot.to_string(),
            });
        };

        let content = Content::new(self.content, self.content_canonical);

        Ok(Order::new(
            OrderId::new(self.id),
            ClientId::new(self.seeker),
            self.published_at,
            OrderTerms::new(self.active_until, content),
            end,
            SlotNumber::new(next_slot),
            offers,
        )
        .with_series(self.series.map(ScheduleId::new)))
    }
}

impl PgOrderRepository {
    pub fn new(transaction: PgTransaction, offers: PgOfferRepository) -> Self {
        Self {
            transaction,
            offers,
        }
    }

    pub async fn insert(&self, order: &Order) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let content = order.terms().content();
        sqlx::query(
            "INSERT INTO orders \
             (id, seeker, published_at, active_until, content, content_canonical, series, next_slot) \
             VALUES ($1, $2, $3, $4, $5::json, $6, $7, $8)",
        )
        .bind(order.id().value())
        .bind(order.seeker().as_str())
        .bind(order.published_at())
        .bind(order.terms().active_until())
        .bind(content.text())
        .bind(content.canonical())
        .bind(order.series().map(ScheduleId::value))
        .bind(order.next_slot().value() as i64)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update(&self, order: &Order) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let end = order.end();
        sqlx::query("UPDATE orders SET ended = $2, ended_at = $3, next_slot = $4 WHERE id = $1")
            .bind(order.id().value())
            .bind(end.map(|end| end.state().name()))
            .bind(end.map(OrderEnd::at))
            .bind(order.next_slot().value() as i64)
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn with_offers(&self, rows: Vec<OrderRow>) -> Result<Vec<Order>, StoreError> {
        let ids: Vec<OrderId> = rows.iter().map(|row| OrderId::new(row.id)).collect();
        let mut offers = self.offers.list_by_orders(&ids).await?;

        rows.into_iter()
            .map(|row| {
                let order_offers = offers.remove(&OrderId::new(row.id)).unwrap_or_default();
                row.into_order(order_offers)
            })
            .collect()
    }
}

const ORDER_COLUMNS: &str = "SELECT id, seeker, published_at, active_until, content::text AS content, \
     content_canonical, series, ended, ended_at, next_slot FROM orders";

fn matching_orders(
    select: &'static str,
    filter: &OrderFilter,
    now: OffsetDateTime,
) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(select);
    query.push(" WHERE true");
    if let Some(seeker) = &filter.seeker {
        query.push(" AND seeker = ").push_bind(seeker.as_str().to_string());
    }
    if let Some(state) = filter.state {
        query.push(" AND CASE WHEN ended IS NOT NULL THEN ended WHEN active_until <= ");
        query.push_bind(now).push(" THEN 'expired' ELSE 'active' END = ").push_bind(state.name());
    }
    if let Some(series) = filter.series {
        query.push(" AND series = ").push_bind(series.value());
    }

    query
}

#[async_trait]
impl OrderRepository for PgOrderRepository {
    async fn find(&self, id: OrderId) -> Result<Option<Order>, StoreError> {
        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            sqlx::query_as(
                "SELECT id, seeker, published_at, active_until, content::text AS content, \
                 content_canonical, series, ended, ended_at, next_slot FROM orders WHERE id = $1",
            )
            .bind(id.value())
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?
        };

        let orders = self.with_offers(rows).await?;

        Ok(orders.into_iter().next())
    }

    async fn list(
        &self,
        filter: &OrderFilter,
        now: OffsetDateTime,
        page: Page,
    ) -> Result<Listed<Order>, StoreError> {
        let mut listed = matching_orders(ORDER_COLUMNS, filter, now);
        listed.push(" ORDER BY position OFFSET ").push_bind(page.offset() as i64);
        listed.push(" LIMIT ").push_bind(page.limit() as i64);
        let mut counted = matching_orders("SELECT count(*) FROM orders", filter, now);

        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            listed
                .build_query_as()
                .fetch_all(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?
        };
        let total: i64 = {
            let mut transaction = self.transaction.lock().await?;
            counted
                .build_query_scalar()
                .fetch_one(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?
        };

        let orders = self.with_offers(rows).await?;

        Ok(Listed::new(orders, total as u64))
    }

    async fn list_active(&self, now: OffsetDateTime) -> Result<Vec<Order>, StoreError> {
        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            sqlx::query_as(
                "SELECT id, seeker, published_at, active_until, content::text AS content, \
                 content_canonical, series, ended, ended_at, next_slot FROM orders \
                 WHERE ended IS NULL AND active_until > $1 ORDER BY position",
            )
            .bind(now)
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?
        };

        self.with_offers(rows).await
    }

    async fn list_due(&self, now: OffsetDateTime) -> Result<Vec<Order>, StoreError> {
        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            sqlx::query_as(
                "SELECT id, seeker, published_at, active_until, content::text AS content, \
                 content_canonical, series, ended, ended_at, next_slot FROM orders \
                 WHERE ended IS NULL AND active_until <= $1 ORDER BY active_until, position",
            )
            .bind(now)
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?
        };

        self.with_offers(rows).await
    }
}
