use counterparty::placing::ids::ScheduleId;
use counterparty::placing::orders::Content;
use counterparty::placing::port::Broker;
use counterparty::placing::schedules::ScheduleTerms;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Task, TaskId, TaskState};
use shopper_domain::task_search::Sought;
use shopper_domain::watch::{WatchCadence, WatchSchedule};
use time::{Duration, OffsetDateTime};
use tracing::warn;

use crate::repositories::{Batches, CommitError, StoreError};
use crate::tasks::TaskTables;
use crate::watches::settle::SettleWatches;
use crate::watches::{ACTIVE_FOR, watch_id};

#[derive(Debug, thiserror::Error)]
pub enum WatchTaskError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error("task {id} is {state}, so it can't be watched")]
    Ended { id: TaskId, state: &'static str },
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

    #[allow(clippy::too_many_arguments)]
    pub async fn run(
        &self,
        person: TelegramId,
        id: TaskId,
        watch: bool,
        days: Option<i64>,
        cadence: Option<WatchCadence>,
        now: OffsetDateTime,
    ) -> Result<Task, WatchTaskError> {
        let Some(task) = self.tables.tasks.find(id).await? else {
            return Err(WatchTaskError::Unknown(id));
        };
        if task.person() != person {
            return Err(WatchTaskError::Unknown(id));
        }
        if !watch {
            return self.stop(task, now).await;
        }

        let days = days.unwrap_or(30);
        if !(1..=90).contains(&days) {
            return Err(WatchTaskError::Days(days));
        }
        match task.state() {
            TaskState::Stopped => {
                return Err(WatchTaskError::Ended {
                    id,
                    state: "stopped",
                });
            }
            TaskState::Failed => {
                return Err(WatchTaskError::Ended {
                    id,
                    state: "failed",
                });
            }
            TaskState::Working | TaskState::Waiting | TaskState::Reported | TaskState::Watching => {
            }
        }

        let cadence =
            cadence.or_else(|| task.watch_cadence()).unwrap_or_else(WatchCadence::default_cadence);
        let until = now + Duration::days(days);
        let searches = self.tables.searches.by_task(id).await?;
        let originals = searches
            .iter()
            .filter(|search| {
                !search.is_watch() && matches!(search.sought(), Sought::Listings { .. })
            })
            .collect::<Vec<_>>();
        let existing = self.tables.schedules.by_task(id).await?;
        let active =
            existing.iter().filter(|watch| watch.state().is_active()).cloned().collect::<Vec<_>>();

        if matches!(task.state(), TaskState::Reported | TaskState::Watching)
            && originals.is_empty()
            && active.is_empty()
        {
            return Err(WatchTaskError::NothingToWatch(id));
        }

        let mut batch = Batch::new();
        let next = if task.state() == TaskState::Reported {
            let listings = self.tables.listings.by_task(id).await?;
            let from = listings.iter().map(|l| l.number().value()).max().unwrap_or(0);
            task.clone().watching_on(cadence, until, from)
        } else if task.watch_cadence() == Some(cadence) && task.watch_until() == Some(until) {
            task.clone()
        } else {
            task.clone().with_watch_request(cadence, until)
        };
        if next != task {
            batch.write(Write::ChangedTask(next.clone()));
        }

        for existing in &active {
            if existing.cadence() == cadence {
                continue;
            }
            let updated = existing.clone().with_cadence(cadence);
            if existing.state() == shopper_domain::watch::WatchState::Running {
                self.save_remote_cadence(&updated).await?;
            }
            batch.write(Write::ChangedWatch(updated));
        }

        for search in &originals {
            let Sought::Listings { name, terms } = search.sought() else {
                continue;
            };
            let covered = active.iter().any(|watch| watch.name() == name && watch.terms() == terms);
            if covered {
                continue;
            }
            let schedule_id = watch_id(
                id,
                &format!(
                    "{}:{}:{name}:{}",
                    existing.len(),
                    search.order().uuid(),
                    until.unix_timestamp()
                ),
            );
            if existing.iter().any(|watch| watch.id() == schedule_id && watch.state().is_active()) {
                continue;
            }
            let watch = WatchSchedule::new(schedule_id, id, name, terms, cadence);
            batch.write(Write::NewWatch(watch));
        }

        if !batch.writes().is_empty() {
            match self.batches.commit(&batch).await {
                Ok(()) => {}
                Err(CommitError::OutdatedTask(_) | CommitError::OutdatedWatch(_)) => {
                    return Err(StoreError::new("watch a task", "it changed meanwhile").into());
                }
                Err(error) => {
                    return Err(StoreError::new("watch a task", &error.to_string()).into());
                }
            }
        }

        let settle = SettleWatches::new(
            self.broker,
            self.tables.tasks,
            self.tables.schedules,
            self.tables.searches,
            self.batches,
        );
        if let Err(error) = settle.run(now).await {
            warn!(%error, "a watch waits to start");
        }

        Ok(next)
    }

    async fn stop(&self, task: Task, now: OffsetDateTime) -> Result<Task, WatchTaskError> {
        let watches = self.tables.schedules.by_task(task.id()).await?;
        let ending = watches
            .into_iter()
            .filter(|watch| watch.state().is_active())
            .map(|watch| watch.ending())
            .collect::<Vec<_>>();
        if task.watch_cadence().is_none()
            && task.state() != TaskState::Watching
            && ending.is_empty()
        {
            return Ok(task);
        }
        let stopped = task.stop_watching();
        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(stopped.clone()));
        for watch in &ending {
            batch.write(Write::ChangedWatch(watch.clone()));
        }
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("stop watching a task", &error.to_string()))?;
        let settle = SettleWatches::new(
            self.broker,
            self.tables.tasks,
            self.tables.schedules,
            self.tables.searches,
            self.batches,
        );
        let _ = settle.run(now).await;
        Ok(stopped)
    }

    async fn save_remote_cadence(&self, watch: &WatchSchedule) -> Result<(), WatchTaskError> {
        let content = Content::typed(watch.terms().to_owned())
            .map_err(|error| WatchTaskError::Place(error.to_string()))?;
        let terms = ScheduleTerms::new(
            content,
            watch.cadence().cron().to_owned(),
            ACTIVE_FOR.to_owned(),
        );
        let id = ScheduleId::new(watch.id().uuid());
        self.broker
            .save_schedule(id, &terms)
            .await
            .map_err(|error| WatchTaskError::Place(error.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::ids::{ClientId, OrderId as BrokerOrderId};
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::{FakeBroker, FakeFinding};
    use shopper_domain::batch::Batch;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::Person;
    use shopper_domain::search::OrderId;
    use shopper_domain::task_search::TaskSearch;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::log::follow_tasks::FollowTasks;
    use crate::repositories::{
        CursorRepository, ListingRepository, TaskRepository, TaskSearchRepository,
    };
    use crate::tasks::end_watches::EndWatches;
    use crate::tasks::report::ReportTask;
    use crate::testing::FakeErrands;
    use crate::watches::place::PlaceWatch;
    use crate::watches::settle::SettleWatches;

    fn broker() -> FakeBroker {
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        FakeBroker::new(connection, Vec::new())
    }

    fn tables<'a>(store: &'a FakeErrands) -> TaskTables<'a> {
        TaskTables::new(store, store, store, store, store)
    }

    fn display_search(task: TaskId, order: OrderId, now: OffsetDateTime) -> TaskSearch {
        TaskSearch::new(
            order,
            task,
            Sought::Listings {
                name: "Dell display".to_owned(),
                terms: r#"{"want":"Dell display"}"#.to_owned(),
            },
            now,
        )
    }

    #[tokio::test]
    async fn watching_schedules_the_tasks_listing_searches_and_opens_the_first_run() {
        let store = FakeErrands::new();
        let broker = broker();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A display",
            "27 inch OLED",
            asked,
        )
        .with_state(TaskState::Reported);
        let now = datetime!(2026-12-22 10:00 UTC);
        let original_order = OrderId::new(Uuid::from_u128(2));
        let original = display_search(task.id(), original_order, now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(original));
        store.commit(&batch).await.unwrap();

        let watched = WatchTask::new(tables(&store), &store, &broker)
            .run(john.telegram(), task.id(), true, Some(30), None, now)
            .await
            .unwrap();

        assert_eq!(watched.state(), TaskState::Watching);
        assert_eq!(watched.watch_cadence(), Some(WatchCadence::Every6Hours));
        assert_eq!(watched.watch_until(), Some(now + Duration::days(30)));
        let watches = store.watches().await;
        assert_eq!(watches.len(), 1);
        assert_eq!(
            watches[0].state(),
            shopper_domain::watch::WatchState::Running
        );
        let order = watches[0].current_order().unwrap();
        let searches = TaskSearchRepository::by_task(&store, task.id()).await.unwrap();
        let scheduled =
            searches.iter().find(|search| search.is_scheduled()).expect("a first run is kept");
        assert_eq!(scheduled.order(), order);
        assert_eq!(scheduled.schedule(), Some(watches[0].id()));
        let remote = broker
            .schedule(counterparty::placing::ids::ScheduleId::new(
                watches[0].id().uuid(),
            ))
            .await
            .unwrap();
        assert_eq!(
            remote.value().state(),
            counterparty::placing::schedules::ScheduleState::Running
        );
        assert_eq!(
            remote.value().current_order().map(|o| o.uuid()),
            Some(order.uuid())
        );
    }

    #[tokio::test]
    async fn each_scheduled_run_opens_a_search_and_a_new_ref_wakes_the_task_once() {
        let store = FakeErrands::new();
        let broker = broker();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A display",
            "27 inch OLED",
            asked,
        )
        .with_state(TaskState::Reported);
        let now = datetime!(2026-12-22 10:00 UTC);
        let original = display_search(task.id(), OrderId::new(Uuid::from_u128(2)), now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(original));
        store.commit(&batch).await.unwrap();
        WatchTask::new(tables(&store), &store, &broker)
            .run(john.telegram(), task.id(), true, Some(30), None, now)
            .await
            .unwrap();
        let watch = store.watches().await.remove(0);
        let cursor = broker.log_end().await.unwrap();
        CursorRepository::put(&store, &cursor).await.unwrap();

        let second = BrokerOrderId::new(Uuid::from_u128(40));
        broker
            .run_schedule(
                counterparty::placing::ids::ScheduleId::new(watch.id().uuid()),
                second,
            )
            .await
            .unwrap();
        let follow = FollowTasks::new(&broker, &store, &store, &store, &store, &store, &store);
        let later = now + Duration::hours(6);
        follow.run(later).await.unwrap();

        let searches = TaskSearchRepository::by_task(&store, task.id()).await.unwrap();
        let run = searches
            .iter()
            .find(|search| search.order().uuid() == second.uuid())
            .expect("the scheduled run is kept");
        assert_eq!(run.schedule(), Some(watch.id()));

        let finding = FakeFinding::new("dubizzle", second, 1, "Dell UltraSharp 27 OLED")
            .with_reference("dell-27");
        broker.post(&finding).await;
        follow.run(later + Duration::minutes(1)).await.unwrap();

        let listings = ListingRepository::by_task(&store, task.id()).await.unwrap();
        assert_eq!(listings.len(), 1);
        assert_eq!(listings[0].title(), "Dell UltraSharp 27 OLED");
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(
            kept.watch_wakes_at(),
            Some(later + Duration::minutes(1) + Duration::minutes(5))
        );

        let cursor = broker.log_end().await.unwrap();
        CursorRepository::put(&store, &cursor).await.unwrap();
        let third = BrokerOrderId::new(Uuid::from_u128(41));
        broker
            .run_schedule(
                counterparty::placing::ids::ScheduleId::new(watch.id().uuid()),
                third,
            )
            .await
            .unwrap();
        follow.run(later + Duration::minutes(2)).await.unwrap();
        broker
            .post(
                &FakeFinding::new("dubizzle", third, 1, "Dell UltraSharp 27 OLED")
                    .with_reference("dell-27"),
            )
            .await;
        follow.run(later + Duration::minutes(3)).await.unwrap();

        let listings = ListingRepository::by_task(&store, task.id()).await.unwrap();
        assert_eq!(listings.len(), 1);
        assert_eq!(listings[0].number().value(), 1);
    }

    #[tokio::test]
    async fn stopping_or_expiring_a_watch_ends_its_schedule() {
        let store = FakeErrands::new();
        let broker = broker();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A display",
            "27 inch OLED",
            asked,
        )
        .with_state(TaskState::Reported);
        let now = datetime!(2026-12-22 10:00 UTC);
        let original = display_search(task.id(), OrderId::new(Uuid::from_u128(2)), now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(original));
        store.commit(&batch).await.unwrap();
        WatchTask::new(tables(&store), &store, &broker)
            .run(john.telegram(), task.id(), true, Some(1), None, now)
            .await
            .unwrap();
        let watch = store.watches().await.remove(0);

        let ended = EndWatches::new(tables(&store), &store)
            .run(now + Duration::days(1) + Duration::minutes(1))
            .await
            .unwrap();
        assert_eq!(ended, 1);
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Reported);
        assert_eq!(kept.watch_cadence(), None);
        assert_eq!(
            store.watches().await[0].state(),
            shopper_domain::watch::WatchState::Ending
        );

        SettleWatches::new(&broker, &store, &store, &store, &store)
            .run(now + Duration::days(1) + Duration::minutes(2))
            .await
            .unwrap();
        assert_eq!(
            store.watches().await[0].state(),
            shopper_domain::watch::WatchState::Ended
        );
        let remote = broker
            .schedule(counterparty::placing::ids::ScheduleId::new(
                watch.id().uuid(),
            ))
            .await
            .unwrap();
        assert_eq!(
            remote.value().state(),
            counterparty::placing::schedules::ScheduleState::Ended
        );
    }

    #[tokio::test]
    async fn stopping_a_watch_ends_its_schedule_and_cancels_its_run() {
        let store = FakeErrands::new();
        let broker = broker();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A display",
            "27 inch OLED",
            asked,
        )
        .with_state(TaskState::Reported);
        let now = datetime!(2026-12-22 10:00 UTC);
        let original = display_search(task.id(), OrderId::new(Uuid::from_u128(2)), now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(original));
        store.commit(&batch).await.unwrap();
        WatchTask::new(tables(&store), &store, &broker)
            .run(john.telegram(), task.id(), true, Some(30), None, now)
            .await
            .unwrap();
        let watch = store.watches().await.remove(0);
        let order = watch.current_order().unwrap();

        let stopped = WatchTask::new(tables(&store), &store, &broker)
            .run(
                john.telegram(),
                task.id(),
                false,
                None,
                None,
                now + Duration::minutes(1),
            )
            .await
            .unwrap();

        assert_eq!(stopped.state(), TaskState::Reported);
        assert_eq!(stopped.watch_cadence(), None);
        assert_eq!(
            store.watches().await[0].state(),
            shopper_domain::watch::WatchState::Ended
        );
        let remote = broker
            .schedule(counterparty::placing::ids::ScheduleId::new(
                watch.id().uuid(),
            ))
            .await
            .unwrap();
        assert_eq!(
            remote.value().state(),
            counterparty::placing::schedules::ScheduleState::Ended
        );

        let cancelled =
            crate::searches::cancel_orders::CancelOrders::new(&store, &store, &store, &broker)
                .run(now + Duration::minutes(2))
                .await
                .unwrap();
        assert_eq!(cancelled, 2);
        let searches = TaskSearchRepository::by_task(&store, task.id()).await.unwrap();
        assert!(
            searches.iter().filter(|search| search.is_scheduled()).all(|search| !search.is_open())
        );
        let remote_order = broker.order(BrokerOrderId::new(order.uuid())).await.unwrap();
        assert_eq!(
            remote_order.order().state(),
            counterparty::placing::orders::OrderState::Cancelled
        );
    }

    #[tokio::test]
    async fn a_watch_left_open_by_the_previous_release_becomes_a_schedule_and_its_old_order_is_canceled()
     {
        let store = FakeErrands::new();
        let broker = broker();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let now = datetime!(2026-12-22 10:00 UTC);
        let until = now + Duration::days(30);
        let task = Task::restored(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A display",
            "27 inch OLED",
            TaskState::Watching,
            shopper_domain::task::Plan::default(),
            asked,
            0,
            Some(until),
            None,
            None,
            3,
            2,
        );
        let original = display_search(task.id(), OrderId::new(Uuid::from_u128(2)), now);
        let old_watch = display_search(task.id(), OrderId::new(Uuid::from_u128(3)), now)
            .with_watch_until(until)
            .asked(&[(
                shopper_domain::search::CounterpartyId::new("dubizzle"),
                "Dubizzle".to_owned(),
            )]);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(original));
        batch.write(Write::NewSearch(old_watch.clone()));
        store.commit(&batch).await.unwrap();

        SettleWatches::new(&broker, &store, &store, &store, &store)
            .run(now + Duration::minutes(1))
            .await
            .unwrap();

        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Watching);
        assert_eq!(kept.watch_cadence(), Some(WatchCadence::Every6Hours));
        assert_eq!(store.watches().await.len(), 1);
        assert_eq!(
            store.watches().await[0].state(),
            shopper_domain::watch::WatchState::Running
        );

        crate::searches::cancel_orders::CancelOrders::new(&store, &store, &store, &broker)
            .run(now + Duration::minutes(2))
            .await
            .unwrap();

        let kept_old =
            TaskSearchRepository::find(&store, old_watch.order()).await.unwrap().unwrap();
        assert!(!kept_old.is_open());
    }

    #[tokio::test]
    async fn a_watch_requested_at_once_searches_on_schedule_and_becomes_watching_at_its_first_report()
     {
        let store = FakeErrands::new();
        let broker = broker();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A display",
            "27 inch OLED",
            asked,
        );
        let now = datetime!(2026-12-22 10:00 UTC);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        store.commit(&batch).await.unwrap();

        let requested = WatchTask::new(tables(&store), &store, &broker)
            .run(
                john.telegram(),
                task.id(),
                true,
                Some(30),
                Some(WatchCadence::Hourly),
                now,
            )
            .await
            .unwrap();
        assert_eq!(requested.state(), TaskState::Working);
        assert_eq!(requested.watch_cadence(), Some(WatchCadence::Hourly));

        PlaceWatch::new(&store, &store, &store)
            .run(
                task.id(),
                "call-1",
                "Dell display",
                r#"{"want":"Dell display"}"#,
            )
            .await
            .unwrap();
        SettleWatches::new(&broker, &store, &store, &store, &store).run(now).await.unwrap();
        assert_eq!(
            store.watches().await[0].state(),
            shopper_domain::watch::WatchState::Running
        );

        ReportTask::new(tables(&store), &store)
            .run(task.id(), "Watching for 27 inch displays.", now)
            .await
            .unwrap();
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Watching);
        assert_eq!(kept.watch_cadence(), Some(WatchCadence::Hourly));
    }
}
