use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shopper_actions::repositories::{CommitError, StoreError, TaskSearchRepository};
use shopper_domain::market::Segment;
use shopper_domain::report::Report;
use shopper_domain::search::{CounterpartyId, OrderId, SearchState, Source, SourceState};
use shopper_domain::task::TaskId;
use shopper_domain::task_search::{Sought, TaskSearch};
use shopper_domain::watch::WatchId;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{ReportDocument, milliseconds, read, time};

pub struct TaskSearchStore {
    pool: SqlitePool,
}

impl TaskSearchStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SoughtDocument {
    Listings {
        name: String,
        terms: String,
    },
    Market {
        segment: String,
    },
    Report {
        about: String,
        questions: Vec<String>,
        reports: Vec<ReportDocument>,
    },
}

impl From<&Sought> for SoughtDocument {
    fn from(sought: &Sought) -> Self {
        match sought {
            Sought::Listings { name, terms } => Self::Listings {
                name: name.clone(),
                terms: terms.clone(),
            },
            Sought::Market { segment } => Self::Market {
                segment: segment.json().to_owned(),
            },
            Sought::Report {
                about,
                questions,
                reports,
            } => Self::Report {
                about: about.clone(),
                questions: questions.clone(),
                reports: reports.iter().map(ReportDocument::from).collect(),
            },
        }
    }
}

impl From<SoughtDocument> for Sought {
    fn from(document: SoughtDocument) -> Self {
        match document {
            SoughtDocument::Listings { name, terms } => Self::Listings { name, terms },
            SoughtDocument::Market { segment } => Self::Market {
                segment: Segment::new(&segment),
            },
            SoughtDocument::Report {
                about,
                questions,
                reports,
            } => Self::Report {
                about,
                questions,
                reports: reports.into_iter().map(Report::from).collect(),
            },
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SourceDocument {
    counterparty: String,
    title: String,
    state: SourceStateDocument,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SourceStateDocument {
    Asked,
    Looking,
    Done,
    Failing { reason: String },
    NotForThis { reason: String },
}

impl From<&Source> for SourceDocument {
    fn from(source: &Source) -> Self {
        let state = match source.state() {
            SourceState::Asked => SourceStateDocument::Asked,
            SourceState::Looking => SourceStateDocument::Looking,
            SourceState::Done => SourceStateDocument::Done,
            SourceState::Failing { reason } => SourceStateDocument::Failing {
                reason: reason.clone(),
            },
            SourceState::NotForThis { reason } => SourceStateDocument::NotForThis {
                reason: reason.clone(),
            },
        };
        Self {
            counterparty: source.counterparty().as_str().to_owned(),
            title: source.title().to_owned(),
            state,
        }
    }
}

impl From<SourceDocument> for Source {
    fn from(document: SourceDocument) -> Self {
        let state = match document.state {
            SourceStateDocument::Asked => SourceState::Asked,
            SourceStateDocument::Looking => SourceState::Looking,
            SourceStateDocument::Done => SourceState::Done,
            SourceStateDocument::Failing { reason } => SourceState::Failing { reason },
            SourceStateDocument::NotForThis { reason } => SourceState::NotForThis { reason },
        };
        Source::new(
            CounterpartyId::new(&document.counterparty),
            &document.title,
            state,
        )
    }
}

#[derive(sqlx::FromRow)]
struct SearchRow {
    order_id: String,
    task: String,
    sought: String,
    sources: String,
    state: String,
    placed_at: i64,
    over_at: Option<i64>,
    watch_until: Option<i64>,
    schedule_id: Option<String>,
    version: u32,
}

impl SearchRow {
    fn new(search: &TaskSearch) -> Result<Self, StoreError> {
        let sought = serde_json::to_string(&SoughtDocument::from(search.sought()))
            .map_err(|error| StoreError::new("write a search", &error.to_string()))?;
        let sources = serde_json::to_string(
            &search.sources().iter().map(SourceDocument::from).collect::<Vec<_>>(),
        )
        .map_err(|error| StoreError::new("write a search's sources", &error.to_string()))?;
        let state = match search.state() {
            SearchState::Due => "due",
            SearchState::Open => "open",
            SearchState::Closed => "closed",
            SearchState::Failed => "failed",
        };
        Ok(Self {
            order_id: search.order().uuid().to_string(),
            task: search.task().to_string(),
            sought,
            sources,
            state: state.to_owned(),
            placed_at: milliseconds(search.placed_at()),
            over_at: search.over_at().map(milliseconds),
            watch_until: search.watch_until().map(milliseconds),
            schedule_id: search.schedule().map(|watch| watch.uuid().to_string()),
            version: search.version(),
        })
    }

    fn search(self) -> Result<TaskSearch, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a search", &reason);
        let order = Uuid::parse_str(&self.order_id)
            .map(OrderId::new)
            .map_err(|error| unreadable(format!("its order doesn't read: {error}")))?;
        let task = Uuid::parse_str(&self.task)
            .map(TaskId::new)
            .map_err(|error| unreadable(format!("its task doesn't read: {error}")))?;
        let sought = Sought::from(read::<SoughtDocument>(&self.sought)?);
        let sources =
            read::<Vec<SourceDocument>>(&self.sources)?.into_iter().map(Source::from).collect();
        let state = match self.state.as_str() {
            "due" => SearchState::Due,
            "open" => SearchState::Open,
            "closed" => SearchState::Closed,
            "failed" => SearchState::Failed,
            other => return Err(unreadable(format!("its state {other:?} is none known"))),
        };
        let placed_at = time(self.placed_at)?;
        let over_at = self.over_at.map(time).transpose()?;
        let watch_until = self.watch_until.map(time).transpose()?;
        let schedule = self
            .schedule_id
            .map(|watch| {
                Uuid::parse_str(&watch)
                    .map(WatchId::new)
                    .map_err(|error| unreadable(format!("its watch doesn't read: {error}")))
            })
            .transpose()?;
        Ok(TaskSearch::restored(
            order,
            task,
            sought,
            state,
            sources,
            placed_at,
            over_at,
            watch_until,
            schedule,
            self.version,
        ))
    }
}

impl TaskSearchStore {
    pub async fn insert(
        connection: &mut SqliteConnection,
        search: &TaskSearch,
    ) -> Result<(), CommitError> {
        let row = SearchRow::new(search)?;
        sqlx::query(
            "INSERT INTO searches (order_id, task, sought, sources, state, placed_at, over_at, watch_until, schedule_id, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (order_id) DO NOTHING",
        )
        .bind(row.order_id)
        .bind(row.task)
        .bind(row.sought)
        .bind(row.sources)
        .bind(row.state)
        .bind(row.placed_at)
        .bind(row.over_at)
        .bind(row.watch_until)
        .bind(row.schedule_id)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a search", &error.to_string()))?;
        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        search: &TaskSearch,
    ) -> Result<(), CommitError> {
        let row = SearchRow::new(search)?;
        let updated = sqlx::query(
            "UPDATE searches SET sought = ?, sources = ?, state = ?, over_at = ?, watch_until = ?, schedule_id = ?, version = ? \
             WHERE order_id = ? AND version = ?",
        )
        .bind(row.sought)
        .bind(row.sources)
        .bind(row.state)
        .bind(row.over_at)
        .bind(row.watch_until)
        .bind(row.schedule_id)
        .bind(row.version)
        .bind(&row.order_id)
        .bind(i64::from(search.version() - 1))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed search", &error.to_string()))?;
        match updated.rows_affected() {
            0 => Err(CommitError::OutdatedSearch(search.order())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl TaskSearchRepository for TaskSearchStore {
    async fn find(&self, order: OrderId) -> Result<Option<TaskSearch>, StoreError> {
        let row = sqlx::query_as::<_, SearchRow>("SELECT * FROM searches WHERE order_id = ?")
            .bind(order.uuid().to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a search", &error.to_string()))?;
        row.map(SearchRow::search).transpose()
    }

    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskSearch>, StoreError> {
        let rows = sqlx::query_as::<_, SearchRow>(
            "SELECT * FROM searches WHERE task = ? ORDER BY placed_at, order_id",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's searches", &error.to_string()))?;
        rows.into_iter().map(SearchRow::search).collect()
    }

    async fn open(&self) -> Result<Vec<TaskSearch>, StoreError> {
        let rows = sqlx::query_as::<_, SearchRow>(
            "SELECT * FROM searches WHERE state IN ('due', 'open') ORDER BY placed_at, order_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read open searches", &error.to_string()))?;
        rows.into_iter().map(SearchRow::search).collect()
    }
}
