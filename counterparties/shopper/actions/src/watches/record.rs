use counterparty::placing::ids::ScheduleId;
use counterparty::placing::port::Broker;
use counterparty::placing::schedules::{Schedule, ScheduleState};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::session::SessionId;
use shopper_domain::task::{Task, TaskState};
use shopper_domain::task_search::TaskSearch;
use shopper_domain::watch::{WatchId, WatchSchedule, WatchState};
use time::OffsetDateTime;

use crate::repositories::{
    Batches, CommitError, StoreError, TaskRepository, TaskSearchRepository, WatchScheduleRepository,
};

#[derive(Debug, thiserror::Error)]
pub enum RecordScheduleError {
    #[error(transparent)]
    Broker(#[from] counterparty::placing::port::BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// keeps a watch and its running order in step with what the broker says
pub struct RecordSchedule<'a> {
    broker: &'a dyn Broker,
    watches: &'a dyn WatchScheduleRepository,
    searches: &'a dyn TaskSearchRepository,
    tasks: &'a dyn TaskRepository,
    batches: &'a dyn Batches,
}

impl<'a> RecordSchedule<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        watches: &'a dyn WatchScheduleRepository,
        searches: &'a dyn TaskSearchRepository,
        tasks: &'a dyn TaskRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            broker,
            watches,
            searches,
            tasks,
            batches,
        }
    }

    pub async fn from_broker(
        &self,
        id: WatchId,
        now: OffsetDateTime,
    ) -> Result<Option<WatchSchedule>, RecordScheduleError> {
        if self.watches.find(id).await?.is_none() {
            return Ok(None);
        }
        let remote = match self.broker.schedule(ScheduleId::new(id.uuid())).await {
            Ok(remote) => remote.value().clone(),
            Err(error) if error.is_refused_as("not_found") => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        self.apply(&remote, now).await
    }

    pub async fn apply(
        &self,
        remote: &Schedule,
        now: OffsetDateTime,
    ) -> Result<Option<WatchSchedule>, RecordScheduleError> {
        let id = WatchId::new(remote.id().uuid());
        for _ in 0..4 {
            let Some(local) = self.watches.find(id).await? else {
                return Ok(None);
            };

            let ending = match remote.state() {
                ScheduleState::Ended => true,
                ScheduleState::Running | ScheduleState::Paused => false,
            };
            let order = remote
                .current_order()
                .map(|order| shopper_domain::search::OrderId::new(order.uuid()));
            let error = remote.last_error().map(str::to_owned);
            let changed = local.state() != WatchState::Ended
                && (ending
                    || local.current_order() != order
                    || local.last_error() != error.as_deref());
            let mut next = local.clone();
            if ending {
                if local.state() != WatchState::Ended {
                    next = local.clone().ended();
                }
            } else if let Some(order) = order
                && local.state() == WatchState::Pending
            {
                next = local.clone().running(order);
            } else if changed {
                next = local.clone().with_broker(order, error.clone());
            }

            let task = self.tasks.find(local.task()).await?;
            let mut batch = Batch::new();
            if next != local {
                batch.write(Write::ChangedWatch(next.clone()));
            }
            if let Some(error) = &error
                && local.last_error() != Some(error.as_str())
                && let Some(task) = &task
                && task.watch_cadence().is_some()
            {
                let text = format!(
                    "(Automatic notice: the watched search \"{}\" for task \"{}\" failed to run: {error}. Tell them briefly.)",
                    local.name(),
                    task.title()
                );
                batch.write(Write::Notice(NewNotice::new(
                    SessionId::chat(task.person()),
                    &text,
                    true,
                    now,
                )));
            }
            if let Some(order) = order
                && matches!(local.state(), WatchState::Pending | WatchState::Running)
                && self.searches.find(order).await?.is_none()
                && let Some(task) = &task
                && wants_watch(task)
            {
                let search = TaskSearch::scheduled(
                    order,
                    task.id(),
                    local.name(),
                    local.terms(),
                    local.id(),
                    now,
                );
                batch.write(Write::NewSearch(search));
            }
            if batch.writes().is_empty() {
                return Ok(Some(next));
            }
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(Some(next)),
                Err(CommitError::OutdatedWatch(_) | CommitError::OutdatedSearch(_)) => continue,
                Err(CommitError::OutdatedTask(_)) => continue,
                Err(error) => {
                    return Err(StoreError::new("record a watch run", &error.to_string()).into());
                }
            }
        }
        Ok(self.watches.find(id).await?)
    }
}

fn wants_watch(task: &Task) -> bool {
    task.watch_cadence().is_some()
        && !matches!(
            task.state(),
            TaskState::Reported | TaskState::Stopped | TaskState::Failed
        )
}
