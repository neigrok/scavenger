use counterparty::placing::port::Broker;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Task, TaskId, TaskOver, TaskState};
use shopper_domain::task_search::Sought;
use shopper_domain::watch::{WatchCadence, WatchSchedule};
use time::{Duration, OffsetDateTime};
use tracing::warn;

use crate::repositories::{Batches, StoreError};
use crate::tasks::TaskTables;
use crate::watches::settle::SettleWatches;
use crate::watches::watch_id;

#[derive(Debug, thiserror::Error)]
pub enum WatchTaskError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error(transparent)]
    Over(#[from] TaskOver),
    #[error("task {0} has no listings to watch")]
    NothingToWatch(TaskId),
    #[error("a watch lasts 1 to 90 days, not {0}")]
    Days(i64),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// starts, changes or ends the watch of a task's listing searches. What was decided is kept first, and the broker is told
// next: a watch it can't hear of now is settled later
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
        let days = days.unwrap_or(30);
        if watch && !(1..=90).contains(&days) {
            return Err(WatchTaskError::Days(days));
        }

        let changed = loop {
            let task = self.tables.tasks.find(id).await?.filter(|task| task.person() == person);
            let Some(task) = task else {
                return Err(WatchTaskError::Unknown(id));
            };

            let (changed, batch) = if watch {
                self.started(task, cadence, now + Duration::days(days)).await?
            } else {
                self.ended(task).await?
            };

            match self.batches.commit(&batch).await {
                Ok(()) => break changed,
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("watch a task", &error.to_string()).into());
                }
            }
        };

        let settle = SettleWatches::new(
            self.broker,
            self.tables.tasks,
            self.tables.schedules,
            self.tables.searches,
            self.batches,
        );
        if let Err(error) = settle.run(now).await {
            warn!(%error, "the broker is to hear of a watch later");
        }

        Ok(changed)
    }

    async fn started(
        &self,
        task: Task,
        cadence: Option<WatchCadence>,
        until: OffsetDateTime,
    ) -> Result<(Task, Batch), WatchTaskError> {
        let id = task.id();
        let searches = self.tables.searches.by_task(id).await?;
        let listings = self.tables.listings.by_task(id).await?;
        let kept = self.tables.schedules.by_task(id).await?;

        let mut watched_terms = Vec::new();
        for watch in kept.iter().filter(|watch| watch.state().is_active()) {
            watched_terms.push((watch.name(), watch.terms()));
        }
        let mut unwatched = Vec::new();
        for search in searches.iter().filter(|search| !search.is_scheduled()) {
            if let Sought::Listings { name, terms } = search.sought()
                && !watched_terms.contains(&(name.as_str(), terms.as_str()))
            {
                watched_terms.push((name, terms));
                unwatched.push((search.order(), name, terms));
            }
        }

        let cadence =
            cadence.or(task.watch_cadence()).unwrap_or_else(WatchCadence::default_cadence);
        let seen = listings.iter().map(|listing| listing.number().value()).max().unwrap_or(0);
        let changed = task.watched(cadence, until, seen)?;
        if changed.state() == TaskState::Watching && watched_terms.is_empty() {
            return Err(WatchTaskError::NothingToWatch(id));
        }

        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(changed.clone()));
        for watch in &kept {
            if watch.state().is_active() && watch.cadence() != cadence {
                batch.write(Write::ChangedWatch(watch.clone().with_cadence(cadence)));
            }
        }
        for (order, name, terms) in unwatched {
            // a search watched again after its watch ended is scheduled anew, as an ended schedule never runs again
            let key = format!("{}:{}", kept.len(), order.uuid());
            let watch = WatchSchedule::new(watch_id(id, &key), id, name, terms, cadence);
            batch.write(Write::NewWatch(watch));
        }

        Ok((changed, batch))
    }

    async fn ended(&self, task: Task) -> Result<(Task, Batch), StoreError> {
        let kept = self.tables.schedules.by_task(task.id()).await?;
        let active = kept.into_iter().filter(|watch| watch.state().is_active()).collect::<Vec<_>>();
        if task.watch_cadence().is_none() && active.is_empty() {
            return Ok((task, Batch::new()));
        }

        let changed = task.unwatched();
        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(changed.clone()));
        for watch in active {
            batch.write(Write::ChangedWatch(watch.ending()));
        }

        Ok((changed, batch))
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
    use shopper_domain::task_report::ReportBody;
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
        .reported(false, 0)
        .unwrap();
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
        .reported(false, 0)
        .unwrap();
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
        let follow = FollowTasks::new(&broker, &store, tables(&store), &store, &store);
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
        .reported(false, 0)
        .unwrap();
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
        .reported(false, 0)
        .unwrap();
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
            .run(
                task.id(),
                ReportBody::Words("Watching for 27 inch displays.".to_owned()),
                now,
            )
            .await
            .unwrap();
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Watching);
        assert_eq!(kept.watch_cadence(), Some(WatchCadence::Hourly));
    }
}
