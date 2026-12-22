use counterparty::placing::ids::ScheduleId;
use counterparty::placing::orders::Content;
use counterparty::placing::port::{Broker, BrokerError};
use counterparty::placing::schedules::ScheduleTerms;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::task::{Task, TaskState};
use shopper_domain::task_search::Sought;
use shopper_domain::watch::{WatchCadence, WatchSchedule, WatchState};
use time::{Duration, OffsetDateTime};

use crate::repositories::{
    Batches, CommitError, StoreError, TaskRepository, TaskSearchRepository, WatchScheduleRepository,
};
use crate::watches::record::{RecordSchedule, RecordScheduleError};
use crate::watches::{ACTIVE_FOR, first_order_id, watch_id};

#[derive(Debug, thiserror::Error)]
pub enum SettleWatchesError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Record(#[from] RecordScheduleError),
}

// turns a task's requested watches into broker schedules, ends the ones no longer wanted, and upgrades
// watches left open by the previous release
pub struct SettleWatches<'a> {
    broker: &'a dyn Broker,
    tasks: &'a dyn TaskRepository,
    watches: &'a dyn WatchScheduleRepository,
    searches: &'a dyn TaskSearchRepository,
    batches: &'a dyn Batches,
}

impl<'a> SettleWatches<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        tasks: &'a dyn TaskRepository,
        watches: &'a dyn WatchScheduleRepository,
        searches: &'a dyn TaskSearchRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            broker,
            tasks,
            watches,
            searches,
            batches,
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<usize, SettleWatchesError> {
        self.convert_legacy(now).await?;
        let unsettled = self.watches.unsettled().await?;
        let mut settled = 0;
        let mut failure = None;
        for watch in unsettled {
            match self.settle_one(&watch, now).await {
                Ok(true) => settled += 1,
                Ok(false) => {}
                Err(error) => {
                    let _ = failure.get_or_insert(error);
                }
            }
        }
        for watch in self.watches.running().await? {
            let task = self.tasks.find(watch.task()).await?;
            if task.as_ref().is_some_and(wants_watch) {
                continue;
            }
            let ended = async {
                self.move_to_ending(&watch).await?;
                self.end(&watch).await
            }
            .await;
            match ended {
                Ok(()) => settled += 1,
                Err(error) => {
                    let _ = failure.get_or_insert(error);
                }
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(settled),
        }
    }

    async fn settle_one(
        &self,
        watch: &WatchSchedule,
        now: OffsetDateTime,
    ) -> Result<bool, SettleWatchesError> {
        match watch.state() {
            WatchState::Pending => {
                let task = self.tasks.find(watch.task()).await?;
                if task.as_ref().is_none_or(|task| !wants_watch(task)) {
                    self.move_to_ending(watch).await?;
                    self.end(watch).await?;
                } else {
                    self.start(watch, now).await?;
                }
                Ok(true)
            }
            WatchState::Ending => {
                self.end(watch).await?;
                Ok(true)
            }
            WatchState::Running | WatchState::Ended => Ok(false),
        }
    }

    pub async fn reconcile(&self, now: OffsetDateTime) -> Result<usize, SettleWatchesError> {
        let running = self.watches.running().await?;
        let record = RecordSchedule::new(
            self.broker,
            self.watches,
            self.searches,
            self.tasks,
            self.batches,
        );
        let mut reconciled = 0;
        for watch in running {
            record.from_broker(watch.id(), now).await?;
            reconciled += 1;
        }
        Ok(reconciled)
    }

    async fn start(
        &self,
        watch: &WatchSchedule,
        now: OffsetDateTime,
    ) -> Result<(), SettleWatchesError> {
        let content = Content::typed(watch.terms().to_owned())
            .map_err(|error| StoreError::new("start a watch", &error.to_string()))?;
        let id = ScheduleId::new(watch.id().uuid());
        let terms = ScheduleTerms::new(
            content,
            watch.cadence().cron().to_owned(),
            ACTIVE_FOR.to_owned(),
        );
        let saved = self.broker.save_schedule(id, &terms).await?;
        let remote = match saved.value().current_order() {
            Some(_) => saved.value().clone(),
            None => self
                .broker
                .run_schedule(
                    id,
                    counterparty::placing::ids::OrderId::new(first_order_id(watch.id()).uuid()),
                )
                .await?
                .value()
                .clone(),
        };
        RecordSchedule::new(
            self.broker,
            self.watches,
            self.searches,
            self.tasks,
            self.batches,
        )
        .apply(&remote, now)
        .await?;
        Ok(())
    }

    async fn end(&self, watch: &WatchSchedule) -> Result<(), SettleWatchesError> {
        let id = ScheduleId::new(watch.id().uuid());
        let ended = match self.broker.end_schedule(id).await {
            Ok(()) => true,
            Err(error)
                if error.is_refused_as("schedule_ended") || error.is_refused_as("not_found") =>
            {
                true
            }
            Err(error) => return Err(error.into()),
        };
        if !ended {
            return Ok(());
        }
        for _ in 0..4 {
            let Some(local) = self.watches.find(watch.id()).await? else {
                return Ok(());
            };
            if local.state() == WatchState::Ended {
                return Ok(());
            }
            let ended = local.ended();
            let mut batch = Batch::new();
            batch.write(Write::ChangedWatch(ended));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(()),
                Err(CommitError::OutdatedWatch(_)) => continue,
                Err(error) => {
                    return Err(StoreError::new("end a watch", &error.to_string()).into());
                }
            }
        }
        Ok(())
    }

    async fn move_to_ending(&self, watch: &WatchSchedule) -> Result<(), SettleWatchesError> {
        for _ in 0..4 {
            let Some(local) = self.watches.find(watch.id()).await? else {
                return Ok(());
            };
            if !local.state().is_active() {
                return Ok(());
            }
            let ending = local.ending();
            let mut batch = Batch::new();
            batch.write(Write::ChangedWatch(ending));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(()),
                Err(CommitError::OutdatedWatch(_)) => continue,
                Err(error) => {
                    return Err(StoreError::new("end an unwanted watch", &error.to_string()).into());
                }
            }
        }
        Ok(())
    }

    async fn convert_legacy(&self, now: OffsetDateTime) -> Result<usize, SettleWatchesError> {
        let mut converted = 0;
        for task in self.tasks.open_all().await? {
            if task.state() != TaskState::Watching || task.watch_cadence().is_some() {
                continue;
            }
            let searches = self.searches.by_task(task.id()).await?;
            let originals = searches
                .iter()
                .filter(|search| {
                    !search.is_watch() && matches!(search.sought(), Sought::Listings { .. })
                })
                .collect::<Vec<_>>();
            if originals.is_empty() {
                continue;
            }
            let existing = self.watches.by_task(task.id()).await?;
            let until = task.watch_until().unwrap_or_else(|| now + Duration::days(30));
            let task_id = task.id();
            let updated = task.with_watch_request(WatchCadence::default_cadence(), until);
            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(updated));
            for search in originals {
                let Sought::Listings { name, terms } = search.sought() else {
                    continue;
                };
                let id = watch_id(task_id, &format!("legacy:{}", search.order().uuid()));
                if existing.iter().any(|watch| watch.id() == id) {
                    continue;
                }
                let watch =
                    WatchSchedule::new(id, task_id, name, terms, WatchCadence::default_cadence());
                batch.write(Write::NewWatch(watch));
            }
            match self.batches.commit(&batch).await {
                Ok(()) => converted += 1,
                Err(CommitError::OutdatedTask(_) | CommitError::OutdatedWatch(_)) => {}
                Err(error) => {
                    return Err(StoreError::new("upgrade a watch", &error.to_string()).into());
                }
            }
        }
        Ok(converted)
    }
}

fn wants_watch(task: &Task) -> bool {
    task.watch_cadence().is_some()
        && !matches!(
            task.state(),
            TaskState::Reported | TaskState::Stopped | TaskState::Failed
        )
}
