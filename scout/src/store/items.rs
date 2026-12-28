use counterparty::placing::ids::OrderId;
use order_content::offer::OfferSheet;
use serde::Deserialize;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::item::{Item, ItemKey, Telling};
use crate::domain::numbers::{ItemNumber, OrderNumber, TellingNumber};
use crate::store::batches::CommitError;
use crate::store::database::StoreError;

pub struct ItemStore {
    pool: SqlitePool,
}

#[derive(Deserialize)]
struct TellingDocument {
    number: i64,
    order_id: Uuid,
    slot: u64,
    #[serde(with = "time::serde::rfc3339")]
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    listed: OfferSheet,
}

impl From<TellingDocument> for Telling {
    fn from(told: TellingDocument) -> Self {
        Telling::stored(
            TellingNumber::new(told.number),
            OrderId::new(told.order_id),
            told.slot,
            told.observed_at,
            told.title,
            told.url,
            told.listed,
        )
    }
}

impl ItemStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn find(&self, number: ItemNumber) -> Result<Option<Item>, StoreError> {
        let row = sqlx::query("SELECT * FROM whole_items WHERE number = ?")
            .bind(number.value())
            .fetch_optional(&self.pool)
            .await?;

        row.as_ref().map(Self::item).transpose()
    }

    pub async fn by_keys(&self, keys: &[ItemKey]) -> Result<Vec<Item>, StoreError> {
        let mut items = Vec::new();
        for key in keys {
            let row = sqlx::query("SELECT * FROM whole_items WHERE source = ? AND name = ?")
                .bind(key.source())
                .bind(key.name())
                .fetch_optional(&self.pool)
                .await?;
            items.extend(row.as_ref().map(Self::item).transpose()?);
        }

        Ok(items)
    }

    // the items of an order, or of all, in the order they last said something
    pub async fn told(&self, order: Option<OrderNumber>) -> Result<Vec<Item>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM whole_items WHERE ?1 IS NULL \
             OR number IN (SELECT item FROM order_items WHERE order_number = ?1) ORDER BY latest",
        )
        .bind(order.map(OrderNumber::value))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(Self::item).collect()
    }

    // those of them that said something since they were seen
    pub async fn unseen(&self, order: Option<OrderNumber>) -> Result<Vec<Item>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM whole_items WHERE (seen IS NULL OR seen < latest) AND (?1 IS NULL \
             OR number IN (SELECT item FROM order_items WHERE order_number = ?1)) ORDER BY latest",
        )
        .bind(order.map(OrderNumber::value))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(Self::item).collect()
    }

    pub async fn last_item(&self) -> Result<ItemNumber, StoreError> {
        let last = sqlx::query_scalar("SELECT coalesce(max(number), 0) FROM items")
            .fetch_one(&self.pool)
            .await?;

        Ok(ItemNumber::new(last))
    }

    pub async fn last_telling(&self) -> Result<TellingNumber, StoreError> {
        let last = sqlx::query_scalar("SELECT coalesce(max(number), 0) FROM tellings")
            .fetch_one(&self.pool)
            .await?;

        Ok(TellingNumber::new(last))
    }

    pub async fn insert(connection: &mut SqliteConnection, item: &Item) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO items (number, source, name, observed_at, seen, version) VALUES (?, ?, ?, ?, ?, 1)",
        )
        .bind(item.number().value())
        .bind(item.key().source())
        .bind(item.key().name())
        .bind(item.observed_at())
        .bind(item.seen().map(TellingNumber::value))
        .execute(connection)
        .await?;

        Ok(())
    }

    pub async fn update(connection: &mut SqliteConnection, item: &Item) -> Result<(), CommitError> {
        let updated = sqlx::query(
            "UPDATE items SET observed_at = ?, seen = ?, version = version + 1 WHERE number = ? AND version = ?",
        )
        .bind(item.observed_at())
        .bind(item.seen().map(TellingNumber::value))
        .bind(item.number().value())
        .bind(item.version())
        .execute(connection)
        .await?;

        CommitError::refuse_outdated(&updated)
    }

    pub async fn insert_telling(
        connection: &mut SqliteConnection,
        item: ItemNumber,
        told: &Telling,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO tellings (number, item, order_id, slot, observed_at, title, url, listed) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(told.number().value())
        .bind(item.value())
        .bind(told.order_id().uuid().to_string())
        .bind(told.slot() as i64)
        .bind(told.observed_at())
        .bind(told.title())
        .bind(told.url())
        .bind(told.listed().json())
        .execute(connection)
        .await?;

        Ok(())
    }

    // an order may find an item it has found already
    pub async fn insert_into_order(
        connection: &mut SqliteConnection,
        order: OrderNumber,
        item: ItemNumber,
    ) -> Result<(), CommitError> {
        sqlx::query("INSERT OR IGNORE INTO order_items (order_number, item) VALUES (?, ?)")
            .bind(order.value())
            .bind(item.value())
            .execute(connection)
            .await?;

        Ok(())
    }

    fn item(row: &SqliteRow) -> Result<Item, StoreError> {
        let tellings = row.try_get::<String, _>("tellings")?;
        let tellings = serde_json::from_str::<Vec<TellingDocument>>(&tellings)
            .map_err(|error| StoreError::Unreadable(error.to_string()))?;
        let mut tellings = tellings.into_iter().map(Telling::from).collect::<Vec<_>>();
        tellings.sort_by_key(Telling::number);

        let number = ItemNumber::new(row.try_get("number")?);
        let Some(latest) = tellings.pop() else {
            return Err(StoreError::Unreadable(format!(
                "the item {number}, which never said a thing"
            )));
        };
        let orders = row.try_get::<String, _>("orders")?;
        let orders = serde_json::from_str::<Vec<i64>>(&orders)
            .map_err(|error| StoreError::Unreadable(error.to_string()))?;
        let key = ItemKey::stored(row.try_get("source")?, row.try_get("name")?);

        Ok(Item::new(number, key, latest).stored(
            tellings,
            orders.into_iter().map(OrderNumber::new).collect(),
            row.try_get("observed_at")?,
            row.try_get::<Option<i64>, _>("seen")?.map(TellingNumber::new),
            row.try_get("version")?,
        ))
    }
}
