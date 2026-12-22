use counterparty::placing::ids::ScheduleId;
use counterparty::placing::port::Broker;
use counterparty::placing::schedules::{Schedule, ScheduleState};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::search::OrderId;
use shopper_domain::session::SessionId;
use shopper_domain::task::Task;
use shopper_domain::task_search::TaskSearch;
use shopper_domain::watch::{WatchId, WatchSchedule, WatchState};
use time::OffsetDateTime;

use crate::repositories::{
    Batches, StoreError, TaskRepository, TaskSearchRepository, WatchScheduleRepository,
};
use crate::watches::first_order_id;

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
        let order = remote.current_order().map(|order| OrderId::new(order.uuid()));
        let error = remote.last_error();

        loop {
            let Some(local) = self.watches.find(id).await? else {
                return Ok(None);
            };
            let task = self.tasks.find(local.task()).await?.filter(Task::wants_watch);
            let first_look = self.searches.find(first_order_id(id)).await?;
            let has_looked = order.is_some() || first_look.is_some();
            let knows_cadence = remote.terms().cron() == local.cadence().cron();

            let next = match (remote.state(), local.state()) {
                (_, WatchState::Ended) => local.clone(),
                (
                    ScheduleState::Ended,
                    WatchState::Pending | WatchState::Running | WatchState::Ending,
                ) => local.clone().ended(),
                (ScheduleState::Running | ScheduleState::Paused, WatchState::Ending) => {
                    local.clone()
                }
                // the broker is still to hear of the watch as it is wanted now
                (ScheduleState::Running | ScheduleState::Paused, WatchState::Pending)
                    if !(has_looked && knows_cadence) =>
                {
                    local.clone()
                }
                (ScheduleState::Running | ScheduleState::Paused, WatchState::Running)
                    if local.current_order() == order && local.last_error() == error =>
                {
                    local.clone()
                }
                (
                    ScheduleState::Running | ScheduleState::Paused,
                    WatchState::Pending | WatchState::Running,
                ) => local.clone().running(order, error.map(str::to_owned)),
            };

            let mut batch = Batch::new();
            if next != local {
                batch.write(Write::ChangedWatch(next.clone()));
            }
            if let Some(task) = &task
                && let Some(error) = next.last_error()
                && local.last_error() != Some(error)
            {
                let told = format!(
                    "(Automatic notice: the watched search \"{}\" for task \"{}\" failed to run: {error}. Tell them \
                     briefly.)",
                    local.name(),
                    task.title()
                );
                let chat = SessionId::chat(task.person());
                batch.write(Write::Notice(NewNotice::new(chat, &told, true, now)));
            }
            if let Some(task) = &task
                && let Some(order) = order
                && local.state().is_active()
                && self.searches.find(order).await?.is_none()
            {
                batch.write(Write::NewSearch(TaskSearch::scheduled(
                    order,
                    task.id(),
                    local.name(),
                    local.terms(),
                    id,
                    now,
                )));
            }

            if batch.writes().is_empty() {
                return Ok(Some(next));
            }
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(Some(next)),
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("record a watch run", &error.to_string()).into());
                }
            }
        }
    }
}
