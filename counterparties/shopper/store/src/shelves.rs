use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shopper_actions::repositories::{CommitError, ShelfRepository, StoreError};
use shopper_domain::listing::ItemId;
use shopper_domain::market::shelf::{Shelf, ShelfAd, Standing};
use shopper_domain::search::CounterpartyId;
use shopper_domain::task::TaskId;
use shopper_domain::watch::WatchId;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{milliseconds, read, time, written};

pub struct ShelfStore {
    pool: SqlitePool,
}

impl ShelfStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn put(connection: &mut SqliteConnection, shelf: &Shelf) -> Result<(), CommitError> {
        let ads = shelf.ads().iter().map(AdDocument::from).collect::<Vec<_>>();

        sqlx::query(
            "INSERT INTO shelves (watch, counterparty, task, ads, known_since, last_roll_at, is_whole) \
             VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (watch, counterparty) DO UPDATE SET \
             ads = excluded.ads, known_since = excluded.known_since, last_roll_at = excluded.last_roll_at, \
             is_whole = excluded.is_whole",
        )
        .bind(shelf.watch().to_string())
        .bind(shelf.counterparty().as_str())
        .bind(shelf.task().to_string())
        .bind(written(&ads)?)
        .bind(shelf.known_since().map(milliseconds))
        .bind(milliseconds(shelf.last_roll_at()))
        .bind(shelf.is_whole())
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a shelf", &error.to_string()))?;

        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct AdDocument {
    item: String,
    first_at: i64,
    last_at: i64,
    standing: StandingDocument,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StandingDocument {
    Listed,
    Missed { since: i64 },
    Gone { since: i64, at: i64 },
}

impl From<&ShelfAd> for AdDocument {
    fn from(ad: &ShelfAd) -> Self {
        let standing = match ad.standing() {
            Standing::Listed => StandingDocument::Listed,
            Standing::Missed { since } => StandingDocument::Missed {
                since: milliseconds(since),
            },
            Standing::Gone { since, at } => StandingDocument::Gone {
                since: milliseconds(since),
                at: milliseconds(at),
            },
        };

        Self {
            item: ad.item().uuid().to_string(),
            first_at: milliseconds(ad.first_at()),
            last_at: milliseconds(ad.last_at()),
            standing,
        }
    }
}

impl TryFrom<AdDocument> for ShelfAd {
    type Error = StoreError;

    fn try_from(ad: AdDocument) -> Result<Self, StoreError> {
        let item = Uuid::parse_str(&ad.item)
            .map_err(|error| StoreError::new("read a shelf's ad", &error.to_string()))?;
        let standing = match ad.standing {
            StandingDocument::Listed => Standing::Listed,
            StandingDocument::Missed { since } => Standing::Missed {
                since: time(since)?,
            },
            StandingDocument::Gone { since, at } => Standing::Gone {
                since: time(since)?,
                at: time(at)?,
            },
        };

        Ok(ShelfAd::restored(
            ItemId::new(item),
            time(ad.first_at)?,
            time(ad.last_at)?,
            standing,
        ))
    }
}

#[derive(sqlx::FromRow)]
struct ShelfRow {
    watch: String,
    counterparty: String,
    task: String,
    ads: String,
    known_since: Option<i64>,
    last_roll_at: i64,
    is_whole: bool,
}

impl ShelfRow {
    fn shelf(self) -> Result<Shelf, StoreError> {
        let unreadable = |error: uuid::Error| StoreError::new("read a shelf", &error.to_string());
        let watch = Uuid::parse_str(&self.watch).map(WatchId::new).map_err(unreadable)?;
        let task = Uuid::parse_str(&self.task).map(TaskId::new).map_err(unreadable)?;
        let ads = read::<Vec<AdDocument>>(&self.ads)?
            .into_iter()
            .map(ShelfAd::try_from)
            .collect::<Result<Vec<_>, StoreError>>()?;

        Ok(Shelf::restored(
            watch,
            task,
            CounterpartyId::new(&self.counterparty),
            ads,
            self.known_since.map(time).transpose()?,
            time(self.last_roll_at)?,
            self.is_whole,
        ))
    }
}

#[async_trait]
impl ShelfRepository for ShelfStore {
    async fn find(
        &self,
        watch: WatchId,
        counterparty: &CounterpartyId,
    ) -> Result<Option<Shelf>, StoreError> {
        let row = sqlx::query_as::<_, ShelfRow>(
            "SELECT * FROM shelves WHERE watch = ? AND counterparty = ?",
        )
        .bind(watch.to_string())
        .bind(counterparty.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a shelf", &error.to_string()))?;

        row.map(ShelfRow::shelf).transpose()
    }

    async fn by_task(&self, task: TaskId) -> Result<Vec<Shelf>, StoreError> {
        let rows = sqlx::query_as::<_, ShelfRow>(
            "SELECT * FROM shelves WHERE task = ? ORDER BY watch, counterparty",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's shelves", &error.to_string()))?;

        rows.into_iter().map(ShelfRow::shelf).collect()
    }
}
