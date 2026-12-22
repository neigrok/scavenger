use counterparty::placing::ids::{OrderId, ScheduleId};
use counterparty::placing::orders::Content;
use counterparty::placing::port::{Broker, BrokerError};
use counterparty::placing::schedules::ScheduleTerms;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::task::Task;
use shopper_domain::watch::{WatchSchedule, WatchState};
use time::OffsetDateTime;

use crate::repositories::{
    Batches, StoreError, TaskRepository, TaskSearchRepository, WatchScheduleRepository,
};
use crate::watches::record::{RecordSchedule, RecordScheduleError};
use crate::watches::{ACTIVE_FOR, first_order_id};

#[derive(Debug, thiserror::Error)]
pub enum SettleWatchesError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Record(#[from] RecordScheduleError),
}

// turns a task's requested watches into broker schedules, and ends the ones no longer wanted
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
            if task.as_ref().is_some_and(Task::wants_watch) {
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
                if task.as_ref().is_none_or(|task| !task.wants_watch()) {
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

        // it looks at once when it starts, and only then: a changed cadence waits for its hour
        let first_look = first_order_id(watch.id());
        let has_looked = saved.value().current_order().is_some()
            || self.searches.find(first_look).await?.is_some();
        let remote = if has_looked {
            saved
        } else {
            self.broker.run_schedule(id, OrderId::new(first_look.uuid())).await?
        };

        RecordSchedule::new(
            self.broker,
            self.watches,
            self.searches,
            self.tasks,
            self.batches,
        )
        .apply(remote.value(), now)
        .await?;
        Ok(())
    }

    async fn end(&self, watch: &WatchSchedule) -> Result<(), SettleWatchesError> {
        match self.broker.end_schedule(ScheduleId::new(watch.id().uuid())).await {
            Ok(()) => {}
            Err(error)
                if error.is_refused_as("schedule_ended") || error.is_refused_as("not_found") => {}
            Err(error) => return Err(error.into()),
        }

        loop {
            let local = self.watches.find(watch.id()).await?;
            let Some(local) = local.filter(|local| local.state() != WatchState::Ended) else {
                return Ok(());
            };

            let mut batch = Batch::new();
            batch.write(Write::ChangedWatch(local.ended()));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(()),
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("end a watch", &error.to_string()).into());
                }
            }
        }
    }

    async fn move_to_ending(&self, watch: &WatchSchedule) -> Result<(), SettleWatchesError> {
        loop {
            let local = self.watches.find(watch.id()).await?;
            let Some(local) = local.filter(|local| local.state().is_active()) else {
                return Ok(());
            };

            let mut batch = Batch::new();
            batch.write(Write::ChangedWatch(local.ending()));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(()),
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("end an unwanted watch", &error.to_string()).into());
                }
            }
        }
    }
}
