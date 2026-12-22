use counterparty::placing::orders::Content;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::task::TaskId;
use shopper_domain::watch::{WatchSchedule, WatchState};

use crate::repositories::{Batches, StoreError, TaskRepository, WatchScheduleRepository};
use crate::watches::watch_id;

#[derive(Debug, thiserror::Error)]
pub enum PlaceWatchError {
    #[error("this task doesn't exist")]
    Unknown(TaskId),
    #[error("task {0} isn't watched, so its searches can't be scheduled")]
    NotWatched(TaskId),
    #[error("the search can't be an order: {0}")]
    Content(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// one listing search of a watched task, kept as a schedule for the broker to run
pub struct PlaceWatch<'a> {
    tasks: &'a dyn TaskRepository,
    watches: &'a dyn WatchScheduleRepository,
    batches: &'a dyn Batches,
}

impl<'a> PlaceWatch<'a> {
    pub fn new(
        tasks: &'a dyn TaskRepository,
        watches: &'a dyn WatchScheduleRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tasks,
            watches,
            batches,
        }
    }

    pub async fn run(
        &self,
        task: TaskId,
        call_id: &str,
        name: &str,
        terms: &str,
    ) -> Result<WatchSchedule, PlaceWatchError> {
        let Some(loaded) = self.tasks.find(task).await? else {
            return Err(PlaceWatchError::Unknown(task));
        };
        let Some(cadence) = loaded.watch_cadence().filter(|_| loaded.wants_watch()) else {
            return Err(PlaceWatchError::NotWatched(task));
        };
        Content::typed(terms.to_owned())
            .map_err(|error| PlaceWatchError::Content(error.to_string()))?;

        let base = format!("search:{call_id}");
        let id = watch_id(task, &base);
        if let Some(existing) = self.watches.find(id).await?
            && existing.state() != WatchState::Ended
        {
            return Ok(existing);
        }
        let kept = self.watches.by_task(task).await?;
        let id = if kept.iter().any(|watch| watch.id() == id) {
            watch_id(task, &format!("{base}:{}", kept.len()))
        } else {
            id
        };

        let watch = WatchSchedule::new(id, task, name, terms, cadence);
        let mut batch = Batch::new();
        batch.write(Write::NewWatch(watch.clone()));
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("keep a watch search", &error.to_string()))?;
        Ok(watch)
    }
}
