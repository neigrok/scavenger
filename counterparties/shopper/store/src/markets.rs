use async_trait::async_trait;
use shopper_actions::repositories::{MarketRepository, StoreError};
use shopper_domain::candidate::FindingPlace;
use shopper_domain::market::{Market, SegmentId};
use shopper_domain::search::{CounterpartyId, OrderId};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{milliseconds, time};

pub struct MarketStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct MarketRow {
    segment: String,
    counterparty: String,
    title: String,
    found_order: String,
    found_slot: i64,
    told_at: i64,
}

impl TryFrom<MarketRow> for Market {
    type Error = StoreError;

    fn try_from(row: MarketRow) -> Result<Self, StoreError> {
        let id = |text: &str| {
            Uuid::parse_str(text).map_err(|error| {
                let reason = format!("\"{text}\" is no uuid: {error}");
                StoreError::new("read a market", &reason)
            })
        };
        let place = FindingPlace::new(OrderId::new(id(&row.found_order)?), row.found_slot as u64);

        Ok(Market::new(
            SegmentId::new(id(&row.segment)?),
            CounterpartyId::new(&row.counterparty),
            &row.title,
            place,
            time(row.told_at)?,
        ))
    }
}

impl MarketStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // in place of the one its counterparty told of its segment before, unless that one is newer
    pub async fn put(connection: &mut SqliteConnection, market: &Market) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO markets (segment, counterparty, title, found_order, found_slot, told_at) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT (segment, counterparty) DO UPDATE SET \
             title = excluded.title, found_order = excluded.found_order, found_slot = excluded.found_slot, \
             told_at = excluded.told_at \
             WHERE excluded.told_at >= markets.told_at",
        )
        .bind(market.segment().uuid().to_string())
        .bind(market.counterparty().as_str())
        .bind(market.title())
        .bind(market.place().order().uuid().to_string())
        .bind(market.place().slot() as i64)
        .bind(milliseconds(market.told_at()))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a market", &error.to_string()))?;

        Ok(())
    }
}

#[async_trait]
impl MarketRepository for MarketStore {
    async fn by_segments(&self, segments: &[SegmentId]) -> Result<Vec<Market>, StoreError> {
        if segments.is_empty() {
            return Ok(Vec::new());
        }

        let mut query = QueryBuilder::<Sqlite>::new("SELECT * FROM markets WHERE segment IN (");
        let mut listed = query.separated(", ");
        for segment in segments {
            listed.push_bind(segment.uuid().to_string());
        }
        query.push(") ORDER BY segment, counterparty");

        let rows = query
            .build_query_as::<MarketRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::new("read markets", &error.to_string()))?;

        rows.into_iter().map(Market::try_from).collect()
    }
}
