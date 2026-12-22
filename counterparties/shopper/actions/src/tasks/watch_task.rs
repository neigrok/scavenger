use counterparty::placing::port::Broker;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Task, TaskId, TaskState};
use shopper_domain::task_search::Sought;
use time::{Duration, OffsetDateTime};

use crate::repositories::{Batches, CommitError, StoreError};
use crate::searches::place_search::PlaceSearch;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum WatchTaskError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error("task {0} hasn't reported yet, so there is nothing to watch")]
    Unreported(TaskId),
    #[error("task {0} has no listings to watch")]
    NothingToWatch(TaskId),
    #[error("a watch lasts 1 to 90 days, not {0}")]
    Days(i64),
    #[error("{0}")]
    Place(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct WatchTask<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
    broker: &'a dyn Broker,
}

impl<'a> WatchTask<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches, broker: &'a dyn Broker) -> Self {
        Self {
            tables,
            batches,
            broker,
        }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: TaskId,
        watch: bool,
        days: Option<i64>,
        now: OffsetDateTime,
    ) -> Result<Task, WatchTaskError> {
        let Some(task) = self.tables.tasks.find(id).await? else {
            return Err(WatchTaskError::Unknown(id));
        };
        if task.person() != person {
            return Err(WatchTaskError::Unknown(id));
        }
        if !watch {
            if task.state() != TaskState::Watching {
                return Ok(task);
            }
            return self.save(task.unwatched()).await;
        }
        if !matches!(task.state(), TaskState::Reported | TaskState::Watching) {
            return Err(WatchTaskError::Unreported(id));
        }
        let days = days.unwrap_or(30);
        if !(1..=90).contains(&days) {
            return Err(WatchTaskError::Days(days));
        }
        let until = now + Duration::days(days);
        let listings = self.tables.listings.by_task(id).await?;
        let from = listings.iter().map(|l| l.number().value()).max().unwrap_or(0);
        let searches = self.tables.searches.by_task(id).await?;
        let listing_searches = searches
            .iter()
            .filter(|s| matches!(s.sought(), Sought::Listings { .. }) && !s.is_watch())
            .collect::<Vec<_>>();
        if listing_searches.is_empty() {
            return Err(WatchTaskError::NothingToWatch(id));
        }
        for search in listing_searches {
            let Sought::Listings { name, terms } = search.sought() else {
                unreachable!("a listing search looks for listings");
            };
            let call_id = format!("watch:{}:{}", search.order().uuid(), until.unix_timestamp());
            PlaceSearch::new(self.tables.searches, self.batches, self.broker)
                .listings_until(id, &call_id, name, terms, until, Some(until), now)
                .await
                .map_err(|e| WatchTaskError::Place(e.to_string()))?;
        }
        self.save(task.watching(until, from)).await
    }

    async fn save(&self, task: Task) -> Result<Task, WatchTaskError> {
        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(task.clone()));
        match self.batches.commit(&batch).await {
            Ok(()) => Ok(task),
            Err(CommitError::OutdatedTask(_)) => {
                Err(StoreError::new("watch a task", "it changed meanwhile").into())
            }
            Err(e) => Err(StoreError::new("watch a task", &e.to_string()).into()),
        }
    }
}
