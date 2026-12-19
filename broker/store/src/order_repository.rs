use async_trait::async_trait;
use broker_actions::repositories::{Listed, OrderFilter, OrderRepository, Page, Serves};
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
    owner: String,
    published_at: OffsetDateTime,
    active_until: OffsetDateTime,
    content: String,
    content_canonical: String,
    series: Option<Uuid>,
    serves: Option<Uuid>,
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
            ClientId::new(self.owner),
            self.published_at,
            OrderTerms::new(self.active_until, content),
            end,
            SlotNumber::new(next_slot),
            offers,
        )
        .with_series(self.series.map(ScheduleId::new))
        .with_serves(self.serves.map(OrderId::new)))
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
             (id, owner, published_at, active_until, content, content_canonical, series, serves, next_slot) \
             VALUES ($1, $2, $3, $4, $5::json, $6, $7, $8, $9)",
        )
        .bind(order.id().value())
        .bind(order.owner().as_str())
        .bind(order.published_at())
        .bind(order.terms().active_until())
        .bind(content.text())
        .bind(content.canonical())
        .bind(order.series().map(ScheduleId::value))
        .bind(order.serves().map(OrderId::value))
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

const ORDER_COLUMNS: &str = "SELECT id, owner, published_at, active_until, content::text AS content, \
     content_canonical, series, serves, ended, ended_at, next_slot FROM orders";

fn matching_orders(
    select: &'static str,
    filter: &OrderFilter,
    now: OffsetDateTime,
) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(select);
    query.push(" WHERE true");
    if let Some(owner) = &filter.owner {
        query.push(" AND owner = ").push_bind(owner.as_str().to_string());
    }
    if let Some(state) = filter.state {
        query.push(" AND CASE WHEN ended IS NOT NULL THEN ended WHEN active_until <= ");
        query.push_bind(now).push(" THEN 'expired' ELSE 'active' END = ").push_bind(state.name());
    }
    if let Some(series) = filter.series {
        query.push(" AND series = ").push_bind(series.value());
    }
    match filter.serves {
        Serves::Anything => {}
        Serves::Nothing => {
            query.push(" AND serves IS NULL");
        }
        Serves::Order(served) => {
            query.push(" AND serves = ").push_bind(served.value());
        }
    }

    query
}

#[async_trait]
impl OrderRepository for PgOrderRepository {
    async fn find(&self, id: OrderId) -> Result<Option<Order>, StoreError> {
        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            QueryBuilder::<Postgres>::new(ORDER_COLUMNS)
                .push(" WHERE id = ")
                .push_bind(id.value())
                .build_query_as()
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
            QueryBuilder::<Postgres>::new(ORDER_COLUMNS)
                .push(" WHERE ended IS NULL AND active_until > ")
                .push_bind(now)
                .push(" ORDER BY position")
                .build_query_as()
                .fetch_all(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?
        };

        self.with_offers(rows).await
    }

    async fn list_due(&self, now: OffsetDateTime) -> Result<Vec<Order>, StoreError> {
        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            QueryBuilder::<Postgres>::new(ORDER_COLUMNS)
                .push(" WHERE ended IS NULL AND active_until <= ")
                .push_bind(now)
                .push(" ORDER BY active_until, position")
                .build_query_as()
                .fetch_all(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?
        };

        self.with_offers(rows).await
    }

    async fn list_below(&self, served: &[OrderId]) -> Result<Vec<Order>, StoreError> {
        let served = served.iter().map(|id| id.value()).collect::<Vec<_>>();

        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            QueryBuilder::<Postgres>::new(
                "WITH RECURSIVE below AS (SELECT id FROM orders WHERE serves = ANY(",
            )
            .push_bind(served)
            .push(
                ") UNION ALL SELECT orders.id FROM orders JOIN below ON orders.serves = below.id) ",
            )
            .push(ORDER_COLUMNS)
            .push(" WHERE id IN (SELECT id FROM below) ORDER BY position")
            .build_query_as()
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?
        };

        self.with_offers(rows).await
    }

    async fn find_starter(&self, id: OrderId) -> Result<Option<Order>, StoreError> {
        let rows: Vec<OrderRow> = {
            let mut transaction = self.transaction.lock().await?;
            QueryBuilder::<Postgres>::new(
                "WITH RECURSIVE above AS (SELECT id, serves FROM orders WHERE id = ",
            )
            .push_bind(id.value())
            .push(
                " UNION ALL SELECT orders.id, orders.serves FROM orders JOIN above ON orders.id = above.serves) ",
            )
            .push(ORDER_COLUMNS)
            .push(" WHERE id = (SELECT id FROM above WHERE serves IS NULL)")
            .build_query_as()
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?
        };

        let orders = self.with_offers(rows).await?;

        Ok(orders.into_iter().next())
    }
}
