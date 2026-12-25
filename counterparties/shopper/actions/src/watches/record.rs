use counterparty::placing::ids::{OrderId as BrokerOrderId, ScheduleId};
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
use crate::searches::read_sources::ReadSources;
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
                // the broker placed the order, so it is the one to say who was asked: those it doesn't name aren't waited for
                let placed = self.broker.order(BrokerOrderId::new(order.uuid())).await?;
                let offered = ReadSources::new(self.broker).run(&placed).await;
                let search =
                    TaskSearch::scheduled(order, task.id(), local.name(), local.terms(), id, now);
                batch.write(Write::NewSearch(search.asked(&offered)));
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

#[cfg(test)]
mod tests {
    use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::orders::{Answer, Answered};
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::FakeBroker;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::task::TaskId;
    use shopper_domain::watch::WatchCadence;
    use time::Duration;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::searches::close_searches::CloseSearches;
    use crate::testing::FakeErrands;
    use crate::watches::place::PlaceWatch;
    use crate::watches::settle::SettleWatches;

    #[tokio::test]
    async fn a_watched_search_waits_for_all_it_went_to_and_not_only_for_the_first_to_pass() {
        let now = datetime!(2026-01-01 10:00 UTC);
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let registered = |id: &str, title: &str| {
            Counterparty::new(
                ClientId::new(id.to_owned()),
                title.to_owned(),
                None,
                now,
                CounterpartyState::Registered,
            )
        };
        let passed = Answered::new(Answer::No, Some("only reports".to_owned()), now);
        let broker = FakeBroker::new(
            connection,
            vec![
                (registered("big-shop", "Big shop"), None),
                (registered("forum", "Forum"), Some(passed)),
            ],
        );

        let store = FakeErrands::new();
        let tables = store.tables();
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john,
            "A pram",
            "Any",
            asked,
        )
        .watched(WatchCadence::Every6Hours, now + Duration::days(30), 0)
        .unwrap();
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        store.commit(&batch).await.unwrap();

        PlaceWatch::new(tables.tasks, tables.schedules, &store)
            .run(task.id(), "call-1", "Prams", r#"{"want":"pram"}"#)
            .await
            .unwrap();
        SettleWatches::new(
            &broker,
            tables.tasks,
            tables.schedules,
            tables.searches,
            &store,
        )
        .run(now)
        .await
        .unwrap();
        let close = CloseSearches::new(tables, &store, &store);
        let closed_at_once = close.run(now + Duration::seconds(1)).await.unwrap();

        let placed = tables.searches.by_task(task.id()).await.unwrap().remove(0);
        let sources = placed.sources().iter();
        let stand = sources.map(|source| (source.title(), source.state().words()));
        assert_eq!(
            stand.collect::<Vec<_>>(),
            [
                ("Big shop", "asked".to_owned()),
                ("Forum", "not for this: only reports".to_owned())
            ]
        );
        assert_eq!(closed_at_once, 0);
        assert_eq!(close.run(now + Duration::minutes(4)).await.unwrap(), 1);
    }
}
