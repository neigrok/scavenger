use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, ListingRepository, StoreError};
use shopper_domain::candidate::{FindingPlace, ItemId, Mark};
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

pub struct ListingStore {
    pool: SqlitePool,
}

impl ListingStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        listing: &Listing,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO listings (task, number, item_key, counterparty, order_id, slot, title, url, mark) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (task, item_key) DO NOTHING",
        )
        .bind(listing.task().to_string())
        .bind(i64::from(listing.number().value()))
        .bind(listing.item().uuid().to_string())
        .bind(listing.counterparty().as_str())
        .bind(listing.place().order().uuid().to_string())
        .bind(listing.place().slot() as i64)
        .bind(listing.title())
        .bind(listing.url())
        .bind(listing.mark().map(|mark| match mark {
            Mark::Liked => "liked",
            Mark::Disliked => "disliked",
        }))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a listing", &error.to_string()))?;
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct ListingRow {
    task: String,
    number: i64,
    item_key: String,
    counterparty: String,
    order_id: String,
    slot: i64,
    title: String,
    url: Option<String>,
    mark: Option<String>,
}

impl ListingRow {
    fn listing(self) -> Result<Listing, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a listing", &reason);
        let task = Uuid::parse_str(&self.task)
            .map(TaskId::new)
            .map_err(|error| unreadable(error.to_string()))?;
        let item = Uuid::parse_str(&self.item_key)
            .map(ItemId::new)
            .map_err(|error| unreadable(error.to_string()))?;
        let order = Uuid::parse_str(&self.order_id)
            .map(OrderId::new)
            .map_err(|error| unreadable(error.to_string()))?;
        let mark = match self.mark.as_deref() {
            None => None,
            Some("liked") => Some(Mark::Liked),
            Some("disliked") => Some(Mark::Disliked),
            Some(other) => return Err(unreadable(format!("its mark {other:?} is none known"))),
        };
        let number = u32::try_from(self.number).map_err(|error| unreadable(error.to_string()))?;
        Ok(Listing::restored(
            task,
            ListingNumber::new(number),
            item,
            CounterpartyId::new(&self.counterparty),
            FindingPlace::new(order, self.slot as u64),
            &self.title,
            self.url.as_deref(),
            mark,
        ))
    }
}

#[async_trait]
impl ListingRepository for ListingStore {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Listing>, StoreError> {
        let rows = sqlx::query_as::<_, ListingRow>(
            "SELECT * FROM listings WHERE task = ? ORDER BY number",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's listings", &error.to_string()))?;
        rows.into_iter().map(ListingRow::listing).collect()
    }

    async fn find(
        &self,
        task: TaskId,
        number: ListingNumber,
    ) -> Result<Option<Listing>, StoreError> {
        let row =
            sqlx::query_as::<_, ListingRow>("SELECT * FROM listings WHERE task = ? AND number = ?")
                .bind(task.to_string())
                .bind(i64::from(number.value()))
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| StoreError::new("find a listing", &error.to_string()))?;
        row.map(ListingRow::listing).transpose()
    }

    async fn next_number(&self, task: TaskId) -> Result<ListingNumber, StoreError> {
        let number: Option<i64> =
            sqlx::query_scalar("SELECT MAX(number) FROM listings WHERE task = ?")
                .bind(task.to_string())
                .fetch_one(&self.pool)
                .await
                .map_err(|error| {
                    StoreError::new("read the next listing number", &error.to_string())
                })?;
        Ok(ListingNumber::new(
            number.map_or(1, |value| value as u32 + 1),
        ))
    }

    async fn set_mark(
        &self,
        task: TaskId,
        number: ListingNumber,
        mark: Option<Mark>,
    ) -> Result<(), StoreError> {
        let mark = mark.map(|m| match m {
            Mark::Liked => "liked",
            Mark::Disliked => "disliked",
        });
        sqlx::query("UPDATE listings SET mark = ? WHERE task = ? AND number = ?")
            .bind(mark)
            .bind(task.to_string())
            .bind(i64::from(number.value()))
            .execute(&self.pool)
            .await
            .map_err(|e| StoreError::new("mark a listing", &e.to_string()))?;
        Ok(())
    }

    async fn count_by_order(
        &self,
        order: OrderId,
    ) -> Result<Vec<(CounterpartyId, usize)>, StoreError> {
        #[derive(sqlx::FromRow)]
        struct CountRow {
            counterparty: String,
            count: i64,
        }
        let rows = sqlx::query_as::<_, CountRow>(
            "SELECT counterparty, COUNT(*) AS count FROM listings WHERE order_id = ? \
             GROUP BY counterparty ORDER BY counterparty",
        )
        .bind(order.uuid().to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("count a search's listings", &error.to_string()))?;
        Ok(rows
            .into_iter()
            .map(|row| (CounterpartyId::new(&row.counterparty), row.count as usize))
            .collect())
    }
}
