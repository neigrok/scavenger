use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use broker_actions::store::{Clock, EventEncoder, Snapshot, Store, StoreError, UnitOfWork};
use broker_domain::event::Seq;
use log::LevelFilter;
use sqlx::ConnectOptions;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgPoolOptions};
use sqlx::{Connection, PgPool};
use time::OffsetDateTime;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::event_log::{LogEnd, PgEventLog};
use crate::event_repository::PgEventRepository;
use crate::forward_clock::ForwardClock;
use crate::pg_transaction::PgTransaction;
use crate::pg_unit::PgUnit;

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

const WRITE_TURN_WAIT: Duration = Duration::from_secs(10);

pub struct Database {
    pool: PgPool,
    clock: ForwardClock,
    encoder: Arc<dyn EventEncoder>,
    log_end: LogEnd,
    writers: Arc<Semaphore>,
}

#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("the database url can't be read: {0}")]
    Url(sqlx::Error),
    #[error("can't connect to the database at {address}: {source}")]
    Connect {
        address: String,
        source: sqlx::Error,
    },
    #[error("can't migrate the database at {address}: {source}")]
    Migrate {
        address: String,
        source: MigrateError,
    },
    #[error("can't read the event log: {0}")]
    EventLog(StoreError),
}

impl Database {
    pub async fn new(
        pool: PgPool,
        clock: Arc<dyn Clock>,
        encoder: Arc<dyn EventEncoder>,
    ) -> Result<Self, DatabaseError> {
        let transaction = pool
            .begin()
            .await
            .map_err(|error| DatabaseError::EventLog(StoreError::Database(error.into())))?;
        let transaction = PgTransaction::new(transaction);
        let (_, last_seq) =
            PgEventLog::new(transaction.clone()).read().await.map_err(DatabaseError::EventLog)?;
        let latest_at = PgEventRepository::new(transaction)
            .latest_at()
            .await
            .map_err(DatabaseError::EventLog)?;

        Ok(Self {
            pool,
            clock: ForwardClock::new(clock, latest_at.unwrap_or(OffsetDateTime::UNIX_EPOCH)),
            encoder,
            log_end: LogEnd::new(last_seq),
            writers: Arc::new(Semaphore::new(1)),
        })
    }

    pub async fn connect(
        url: &str,
        clock: Arc<dyn Clock>,
        encoder: Arc<dyn EventEncoder>,
    ) -> Result<Self, DatabaseError> {
        // a statement earns a warning once it is slow enough to hold up all that waits on it
        let options = PgConnectOptions::from_str(url)
            .map_err(DatabaseError::Url)?
            .log_slow_statements(LevelFilter::Warn, Duration::from_secs(10));
        let address = format!(
            "{}:{}/{}",
            options.get_host(),
            options.get_port(),
            options.get_database().unwrap_or("(default)")
        );

        let mut connection = PgConnection::connect_with(&options).await.map_err(|source| {
            DatabaseError::Connect {
                address: address.clone(),
                source,
            }
        })?;
        MIGRATOR.run(&mut connection).await.map_err(|source| DatabaseError::Migrate {
            address: address.clone(),
            source,
        })?;
        connection.close().await.map_err(|source| DatabaseError::Connect {
            address: address.clone(),
            source,
        })?;

        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await
            .map_err(|source| DatabaseError::Connect { address, source })?;

        Self::new(pool, clock, encoder).await
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[async_trait]
impl Store for Database {
    async fn read(&self) -> Result<Box<dyn Snapshot>, StoreError> {
        let mut transaction =
            self.pool.begin().await.map_err(|error| StoreError::Database(error.into()))?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        let unit = PgUnit::read(
            PgTransaction::new(transaction),
            &self.clock,
            self.encoder.clone(),
            self.log_end.clone(),
        )
        .await?;

        Ok(Box::new(unit))
    }

    async fn write(&self) -> Result<Box<dyn UnitOfWork>, StoreError> {
        let Ok(permit) = timeout(WRITE_TURN_WAIT, self.writers.clone().acquire_owned()).await
        else {
            let waited = WRITE_TURN_WAIT.as_secs();
            return Err(StoreError::Database(
                format!("no write turn came free within {waited} s").into(),
            ));
        };
        let permit = permit.map_err(|error| StoreError::Database(error.into()))?;
        let transaction =
            self.pool.begin().await.map_err(|error| StoreError::Database(error.into()))?;

        let unit = PgUnit::write(
            PgTransaction::new(transaction),
            permit,
            &self.clock,
            self.encoder.clone(),
            self.log_end.clone(),
        )
        .await?;

        Ok(Box::new(unit))
    }

    async fn wait_for_events_after(&self, seq: Seq) {
        self.log_end.wait_past(seq).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use broker_actions::counterparties::list_counterparties::ListCounterparties;
    use broker_actions::counterparties::register_counterparty::RegisterCounterparty;
    use broker_actions::events::read_events::{LogPage, LogQuery, ReadEvents};
    use broker_actions::orders::answer_offer::AnswerOffer;
    use broker_actions::orders::cancel_order::CancelOrder;
    use broker_actions::orders::get_order::GetOrder;
    use broker_actions::orders::list_orders::ListOrders;
    use broker_actions::orders::publish_order::PublishOrder;
    use broker_actions::repositories::{FindingFilter, OrderFilter, Page};
    use broker_actions::schedules::pause_schedule::PauseSchedule;
    use broker_actions::schedules::put_schedule::PutSchedule;
    use broker_actions::schedules::resume_schedule::ResumeSchedule;
    use broker_actions::schedules::run_due_schedules::RunDueSchedules;
    use broker_actions::slots::reserve_slots::ReserveSlots;
    use broker_actions::store::{Clock, EventEncoder, Store};
    use broker_domain::batch::{Batch, Write};
    use broker_domain::client::ClientId;
    use broker_domain::counterparty::{Counterparty, CounterpartyState, Profile};
    use broker_domain::cron::Cron;
    use broker_domain::event::{Event, EventKind, Seq};
    use broker_domain::order::{
        Answer, Content, OrderId, OrderState, OrderTerms, ReservationId, Reserved,
    };
    use broker_domain::schedule::{Run, ScheduleId, ScheduleTerms};
    use sqlx::types::Uuid;
    use sqlx::{AssertSqlSafe, PgPool, Row};
    use time::OffsetDateTime;
    use time::macros::datetime;
    use tokio::time::{Instant, timeout};
    use tokio_util::sync::CancellationToken;

    use super::{Database, MIGRATOR};
    use crate::slot_repository::findings_query;

    struct SteppedClock(Mutex<OffsetDateTime>);

    impl SteppedClock {
        fn at_nine() -> Arc<SteppedClock> {
            Arc::new(SteppedClock(Mutex::new(datetime!(2026-01-01 9:00 UTC))))
        }

        fn set(&self, now: OffsetDateTime) {
            *self.0.lock().unwrap() = now;
        }
    }

    impl Clock for SteppedClock {
        fn now(&self) -> OffsetDateTime {
            *self.0.lock().unwrap()
        }
    }

    struct Labels;

    impl EventEncoder for Labels {
        fn encode(&self, event: &Event, _at: OffsetDateTime) -> String {
            let subject = match event {
                Event::CounterpartyRegistered(counterparty)
                | Event::CounterpartyUnregistered(counterparty) => {
                    counterparty.id().as_str().to_string()
                }
                Event::OrderPublished(order) | Event::OrderEnded(order) => {
                    order.id().value().as_u128().to_string()
                }
                Event::OfferAnswered(offer) | Event::OfferLooked(offer) => {
                    offer.counterparty().as_str().to_string()
                }
                Event::SlotsReserved(reservation) => {
                    reservation.counterparty().as_str().to_string()
                }
                Event::FindingPosted { slot, .. } | Event::SlotReleased(slot) => {
                    slot.holder().as_str().to_string()
                }
                Event::ScheduleChanged(schedule) => schedule.id().value().as_u128().to_string(),
            };

            format!("\"{} {subject}\"", event.kind().name())
        }
    }

    struct HeavyEvents;

    impl EventEncoder for HeavyEvents {
        fn encode(&self, _event: &Event, _at: OffsetDateTime) -> String {
            format!("\"{}\"", "x".repeat(900 * 1024))
        }
    }

    async fn database(pool: PgPool, clock: &Arc<SteppedClock>) -> Database {
        Database::new(pool, clock.clone(), Arc::new(Labels)).await.unwrap()
    }

    async fn register(database: &Database, id: &str) {
        let id = ClientId::new(id.to_string());
        let profile = Profile::new(format!("Counterparty {}", id.as_str()), None);

        RegisterCounterparty::new(database).run(&id, profile).await.unwrap();
    }

    async fn publish(database: &Database, owner: &str, id: u128, active_until: OffsetDateTime) {
        let owner = ClientId::new(owner.to_string());
        let terms = OrderTerms::new(
            active_until,
            Content::new("{}".to_string(), "{}".to_string()),
        );

        PublishOrder::new(database)
            .run(&owner, OrderId::new(Uuid::from_u128(id)), terms, None)
            .await
            .unwrap();
    }

    async fn make_ready(pool: &PgPool, order_id: OrderId, numbers: &[i64]) {
        sqlx::query(
            "WITH batch AS ( \
                 SELECT n, (SELECT coalesce(max(seq), 0) FROM events) + ordinality AS seq \
                 FROM unnest($1::bigint[]) WITH ORDINALITY AS given (n, ordinality)), \
             posted AS ( \
                 INSERT INTO events (seq, type, at, data, size) \
                 SELECT seq, 'finding.posted', '2026-01-01T09:30:00Z', '{}', 2 FROM batch) \
             UPDATE slots SET state = 'ready', closed_at = '2026-01-01T09:30:00Z', \
                 observed_at = '2026-01-01T09:20:00Z', title = 'Big finding', ref = 'ad-' || (slots.n % 100), \
                 posted_seq = batch.seq \
             FROM batch WHERE slots.order_id = $2 AND slots.n = batch.n",
        )
        .bind(numbers)
        .bind(order_id.value())
        .execute(pool)
        .await
        .unwrap();
    }

    fn query_after(after: u64) -> LogQuery {
        LogQuery {
            after: Seq::new(after),
            kinds: vec![],
            log_id: None,
            limit: 100,
            wait: Duration::from_secs(10),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_second_migration_run_changes_nothing(pool: PgPool) {
        MIGRATOR.run(&pool).await.unwrap();
        let first_log_id: (sqlx::types::Uuid,) =
            sqlx::query_as("SELECT id FROM event_log").fetch_one(&pool).await.unwrap();

        MIGRATOR.run(&pool).await.unwrap();
        let second_log_id: (sqlx::types::Uuid,) =
            sqlx::query_as("SELECT id FROM event_log").fetch_one(&pool).await.unwrap();

        assert_eq!(first_log_id, second_log_id);
    }

    #[sqlx::test]
    async fn concurrent_writes_commit_events_in_seq_order_and_a_reader_skips_none(pool: PgPool) {
        let database = Arc::new(database(pool, &SteppedClock::at_nine()).await);

        let reader = {
            let database = database.clone();
            tokio::spawn(async move {
                let running = CancellationToken::new();
                let mut seen = Vec::new();
                while seen.len() < 20 {
                    let page = ReadEvents::new(&*database, &running)
                        .run(&query_after(seen.len() as u64))
                        .await
                        .unwrap();
                    seen.extend(page.events.iter().map(|event| event.seq().value()));
                }
                seen
            })
        };

        let registrations: Vec<_> = (1..=20)
            .map(|number| {
                let database = database.clone();
                tokio::spawn(
                    async move { register(&database, &format!("counterparty-{number}")).await },
                )
            })
            .collect();
        for registration in registrations {
            registration.await.unwrap();
        }

        let seen = reader.await.unwrap();
        assert_eq!(seen, (1..=20).collect::<Vec<u64>>());
    }

    #[sqlx::test]
    async fn writers_wait_for_their_turn_without_a_connection_and_read_the_clock_once_it_comes(
        pool: PgPool,
    ) {
        let clock = SteppedClock::at_nine();
        let database = Arc::new(database(pool, &clock).await);
        let first = database.write().await.unwrap();

        let queued: Vec<_> = (0..30)
            .map(|_| {
                let database = database.clone();
                tokio::spawn(async move {
                    let unit = database.write().await.unwrap();
                    let now = unit.now();
                    unit.commit().await.unwrap();
                    now
                })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(100)).await;

        let read_meanwhile = timeout(Duration::from_secs(1), database.read()).await;
        assert!(matches!(read_meanwhile, Ok(Ok(_))));

        clock.set(datetime!(2026-01-01 9:05 UTC));
        first.commit().await.unwrap();
        let mut times = Vec::new();
        for writer in queued {
            times.push(writer.await.unwrap());
        }

        assert_eq!(times, vec![datetime!(2026-01-01 9:05 UTC); 30]);
    }

    #[sqlx::test]
    async fn counterparties_list_in_the_order_they_registered_even_within_one_millisecond(
        pool: PgPool,
    ) {
        let database = database(pool, &SteppedClock::at_nine()).await;

        register(&database, "zed").await;
        register(&database, "abe").await;

        let listed = ListCounterparties::new(&database).run(None, Page::new(0, 50)).await.unwrap();
        let ids: Vec<&str> =
            listed.value().items().iter().map(|counterparty| counterparty.id().as_str()).collect();
        assert_eq!(ids, ["zed", "abe"]);
    }

    #[sqlx::test]
    async fn a_waiting_reader_wakes_as_soon_as_an_event_commits(pool: PgPool) {
        let database = database(pool, &SteppedClock::at_nine()).await;
        let started = Instant::now();

        let running = CancellationToken::new();
        let reader = ReadEvents::new(&database, &running);
        let from_the_start = query_after(0);
        let first_page = reader.run(&from_the_start);
        let late_registration = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            register(&database, "jane").await;
        };
        let (page, ()) = tokio::join!(first_page, late_registration);

        let seqs: Vec<u64> = page.unwrap().events.iter().map(|event| event.seq().value()).collect();
        assert_eq!(seqs, [1]);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[sqlx::test]
    async fn a_filter_that_matches_nothing_still_moves_the_cursor_past_what_it_skipped(
        pool: PgPool,
    ) {
        let database = database(pool, &SteppedClock::at_nine()).await;
        register(&database, "jane").await;

        let running = CancellationToken::new();
        let departures_only = LogQuery {
            kinds: vec![EventKind::CounterpartyUnregistered],
            wait: Duration::from_millis(100),
            ..query_after(0)
        };
        let page = ReadEvents::new(&database, &running).run(&departures_only).await.unwrap();

        assert_eq!(page.events, []);
        assert_eq!(page.next_after, Seq::new(1));
    }

    #[sqlx::test]
    async fn an_event_page_ends_with_the_event_that_takes_it_past_four_mebibytes(pool: PgPool) {
        let clock = SteppedClock::at_nine();
        let database = Database::new(pool, clock.clone(), Arc::new(HeavyEvents)).await.unwrap();

        for id in 1..=6 {
            publish(&database, "john", id, datetime!(2026-01-01 10:00 UTC)).await;
        }

        let running = CancellationToken::new();
        let reader = ReadEvents::new(&database, &running);
        let first = reader.run(&query_after(0)).await.unwrap();
        let second = reader.run(&query_after(first.next_after.value())).await.unwrap();

        let seqs = |page: &LogPage| -> Vec<u64> {
            page.events.iter().map(|event| event.seq().value()).collect()
        };
        assert_eq!(
            (seqs(&first), first.next_after),
            (vec![1, 2, 3, 4, 5], Seq::new(5))
        );
        assert_eq!((seqs(&second), second.next_after), (vec![6], Seq::new(6)));
    }

    #[sqlx::test]
    async fn a_write_that_fails_leaves_no_event_and_the_log_end_where_it_was(pool: PgPool) {
        let database = database(pool, &SteppedClock::at_nine()).await;
        let jane = Counterparty::new(
            ClientId::new("jane".to_string()),
            Profile::new("Cars in Dubai".to_string(), None),
            datetime!(2026-01-01 9:00 UTC),
            CounterpartyState::Registered,
        );

        let mut twice = Batch::new();
        twice.write(Write::NewCounterparty(jane.clone()));
        twice.write(Write::NewCounterparty(jane.clone()));
        twice.record(Event::CounterpartyRegistered(jane));
        let mut unit = database.write().await.unwrap();
        let applied = unit.apply(twice).await;
        drop(unit);

        let snapshot = database.read().await.unwrap();
        let listed = snapshot.events().list_after(Seq::new(0), &[], 100).await.unwrap();
        let events = listed.events();
        assert!(applied.is_err());
        assert_eq!(events, []);
        assert_eq!(snapshot.events_seq(), Seq::new(0));
    }

    #[sqlx::test]
    async fn a_write_first_ends_every_due_order_earliest_first(pool: PgPool) {
        let clock = SteppedClock::at_nine();
        let database = database(pool, &clock).await;

        publish(&database, "john", 1, datetime!(2026-01-01 10:00 UTC)).await;
        publish(&database, "john", 2, datetime!(2026-01-01 9:30 UTC)).await;

        clock.set(datetime!(2026-01-01 11:00 UTC));
        register(&database, "jane").await;

        let snapshot = database.read().await.unwrap();
        let listed = snapshot.events().list_after(Seq::new(0), &[], 100).await.unwrap();
        let events = listed.events();
        let labels: Vec<&str> = events.iter().map(|event| event.data()).collect();
        assert_eq!(
            labels,
            [
                r#""order.published 1""#,
                r#""order.published 2""#,
                r#""order.ended 2""#,
                r#""order.ended 1""#,
                r#""counterparty.registered jane""#,
            ]
        );
    }

    #[sqlx::test]
    async fn one_owners_orders_page_without_skips_or_repeats_while_others_publish_and_end(
        pool: PgPool,
    ) {
        let clock = SteppedClock::at_nine();
        let database = database(pool, &clock).await;
        let johns = OrderFilter {
            owner: Some(ClientId::new("john".to_string())),
            ..OrderFilter::default()
        };
        let page = |offset: u64| {
            let lister = ListOrders::new(&database);
            let johns = johns.clone();
            async move {
                let listed = lister.run(&johns, Page::new(offset, 1)).await.unwrap();
                listed
                    .value()
                    .items()
                    .iter()
                    .map(|order| order.id().value().as_u128())
                    .collect::<Vec<_>>()
            }
        };

        publish(&database, "john", 1, datetime!(2026-01-01 10:00 UTC)).await;
        publish(&database, "mary", 2, datetime!(2026-01-01 10:00 UTC)).await;
        publish(&database, "john", 3, datetime!(2026-01-01 9:30 UTC)).await;
        let first_page = page(0).await;

        clock.set(datetime!(2026-01-01 9:40 UTC));
        publish(&database, "mary", 4, datetime!(2026-01-01 10:00 UTC)).await;
        publish(&database, "john", 5, datetime!(2026-01-01 10:00 UTC)).await;
        let second_page = page(1).await;
        let third_page = page(2).await;

        assert_eq!([first_page, second_page, third_page].concat(), [1, 3, 5]);
    }

    #[sqlx::test]
    async fn time_never_runs_back_when_the_clock_steps_back_nor_across_a_restart(pool: PgPool) {
        let clock = SteppedClock::at_nine();
        let running = database(pool.clone(), &clock).await;
        let john = ClientId::new("john".to_string());
        let order_id = OrderId::new(Uuid::from_u128(1));

        publish(&running, "john", 1, datetime!(2026-01-01 9:30 UTC)).await;

        clock.set(datetime!(2026-01-01 9:31 UTC));
        let judged = GetOrder::new(&running).run(order_id).await.unwrap().unwrap();

        clock.set(datetime!(2026-01-01 9:29 UTC));
        let cancelled = CancelOrder::new(&running).run(&john, order_id).await;
        register(&running, "jane").await;
        let counterparties =
            ListCounterparties::new(&running).run(None, Page::new(0, 10)).await.unwrap();

        let restarted = database(pool, &clock).await;
        let now_after_restart = restarted.read().await.unwrap().now();

        assert_eq!(judged.value().state(judged.at()), OrderState::Expired);
        assert_eq!(
            cancelled.err().map(|error| error.to_string()),
            Some(
                "order 00000000-0000-0000-0000-000000000001 is expired and can't be cancelled"
                    .to_string()
            )
        );
        assert_eq!(
            counterparties
                .value()
                .items()
                .iter()
                .map(|counterparty| counterparty.registered_at())
                .collect::<Vec<_>>(),
            [datetime!(2026-01-01 9:31 UTC)]
        );
        assert_eq!(now_after_restart, datetime!(2026-01-01 9:31 UTC));
    }

    #[sqlx::test]
    async fn counterparties_reserving_at_once_share_no_slot_number_and_skip_none(pool: PgPool) {
        let database = Arc::new(database(pool, &SteppedClock::at_nine()).await);
        let order_id = OrderId::new(Uuid::from_u128(1));

        register(&database, "jane").await;
        register(&database, "joe").await;
        publish(&database, "john", 1, datetime!(2026-01-01 10:00 UTC)).await;
        for counterparty in ["jane", "joe"] {
            let counterparty = ClientId::new(counterparty.to_string());
            AnswerOffer::new(&*database)
                .run(&counterparty, order_id, Answer::Yes, None)
                .await
                .unwrap();
        }

        let reserving: Vec<_> = (1..=20u32)
            .map(|reservation| {
                let database = database.clone();
                let counterparty = ["jane", "joe"][reservation as usize % 2];
                tokio::spawn(async move {
                    let counterparty = ClientId::new(counterparty.to_string());
                    let id = ReservationId::new(Uuid::from_u128(u128::from(reservation) + 100));
                    let reserved = ReserveSlots::new(&*database)
                        .run(&counterparty, order_id, id, reservation % 3 + 1)
                        .await
                        .unwrap();
                    match reserved.into_value() {
                        Reserved::New(reservation) => reservation.numbers(),
                        Reserved::Repeat(_) => unreachable!("every reservation id is new"),
                    }
                })
            })
            .collect();
        let mut numbers = Vec::new();
        for reserved in reserving {
            numbers.extend(reserved.await.unwrap().iter().map(|n| n.value()));
        }
        numbers.sort_unstable();

        let handed_out: u64 = (1..=20u64).map(|reservation| reservation % 3 + 1).sum();
        assert_eq!(numbers, (1..=handed_out).collect::<Vec<_>>());
    }

    #[sqlx::test]
    async fn open_slots_expire_with_their_order_whether_it_runs_out_or_is_cancelled(pool: PgPool) {
        let clock = SteppedClock::at_nine();
        let database = database(pool.clone(), &clock).await;
        let jane = ClientId::new("jane".to_string());
        let john = ClientId::new("john".to_string());

        register(&database, "jane").await;
        publish(&database, "john", 1, datetime!(2026-01-01 9:30 UTC)).await;
        publish(&database, "john", 2, datetime!(2026-01-01 10:00 UTC)).await;
        for order in [1, 2] {
            let order_id = OrderId::new(Uuid::from_u128(order));
            let reservation_id = ReservationId::new(Uuid::from_u128(order + 100));
            AnswerOffer::new(&database).run(&jane, order_id, Answer::Yes, None).await.unwrap();
            ReserveSlots::new(&database).run(&jane, order_id, reservation_id, 2).await.unwrap();
        }

        clock.set(datetime!(2026-01-01 9:15 UTC));
        let order_2 = OrderId::new(Uuid::from_u128(2));
        CancelOrder::new(&database).run(&john, order_2).await.unwrap();

        clock.set(datetime!(2026-01-01 9:45 UTC));
        register(&database, "joe").await;

        let slots: Vec<(i64, String, Option<OffsetDateTime>)> =
            sqlx::query_as("SELECT n, state, closed_at FROM slots ORDER BY order_id, n")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            slots,
            [
                (
                    1,
                    "expired".to_string(),
                    Some(datetime!(2026-01-01 9:30 UTC))
                ),
                (
                    2,
                    "expired".to_string(),
                    Some(datetime!(2026-01-01 9:30 UTC))
                ),
                (
                    1,
                    "expired".to_string(),
                    Some(datetime!(2026-01-01 9:15 UTC))
                ),
                (
                    2,
                    "expired".to_string(),
                    Some(datetime!(2026-01-01 9:15 UTC))
                ),
            ]
        );
    }

    #[sqlx::test]
    async fn a_counterparties_findings_page_in_the_order_they_became_ready_while_more_become_ready(
        pool: PgPool,
    ) {
        let clock = SteppedClock::at_nine();
        let database = database(pool.clone(), &clock).await;
        let jane = ClientId::new("jane".to_string());
        let counterparties: Vec<ClientId> = (1..10)
            .map(|i| ClientId::new(format!("counterparty-{i}")))
            .chain([jane.clone()])
            .collect();
        let order_id = OrderId::new(Uuid::from_u128(1));

        for counterparty in &counterparties {
            register(&database, counterparty.as_str()).await;
        }
        publish(&database, "john", 1, datetime!(2026-01-01 10:00 UTC)).await;
        for (reservation, counterparty) in counterparties.iter().enumerate() {
            let reservation_id = ReservationId::new(Uuid::from_u128(100 + reservation as u128));
            AnswerOffer::new(&database)
                .run(counterparty, order_id, Answer::Yes, None)
                .await
                .unwrap();
            ReserveSlots::new(&database)
                .run(counterparty, order_id, reservation_id, 100)
                .await
                .unwrap();
        }

        let readiness: Vec<i64> = (0..1_000).map(|i| i * 7_919 % 1_000 + 1).collect();
        let mut batches = readiness.chunks(100);
        let jane_only = FindingFilter {
            counterparty: Some(jane.clone()),
            ..FindingFilter::default()
        };
        let mut paged = Vec::new();
        let mut last_total;
        loop {
            let snapshot = database.read().await.unwrap();
            let page = Page::new(paged.len() as u64, 10);
            let findings = snapshot.slots().list_findings(&jane_only, page).await.unwrap();
            paged.extend(findings.items().iter().map(|finding| finding.n().value() as i64));
            last_total = findings.total();

            match batches.next() {
                Some(batch) => make_ready(&pool, order_id, batch).await,
                None if findings.items().is_empty() => break,
                None => {}
            }
        }

        let jane_holds = |n: &i64| *n > 900;
        let jane_readiness: Vec<i64> = readiness.iter().copied().filter(jane_holds).collect();
        assert_eq!((paged.len(), last_total), (100, 100));
        assert_eq!(paged, jane_readiness);
    }

    #[sqlx::test]
    async fn each_finding_filter_reads_through_its_own_index(pool: PgPool) {
        let clock = SteppedClock::at_nine();
        let database = database(pool.clone(), &clock).await;
        let counterparties: Vec<ClientId> =
            (0..100).map(|k| ClientId::new(format!("counterparty-{k}"))).collect();
        let order_ids: Vec<OrderId> =
            (0..100).map(|k| OrderId::new(Uuid::from_u128(k + 1))).collect();

        for counterparty in &counterparties {
            register(&database, counterparty.as_str()).await;
        }
        for (k, (counterparty, &order_id)) in counterparties.iter().zip(&order_ids).enumerate() {
            let reservation_id = ReservationId::new(Uuid::from_u128(1_000 + k as u128));
            publish(
                &database,
                "john",
                k as u128 + 1,
                datetime!(2026-01-01 10:00 UTC),
            )
            .await;
            AnswerOffer::new(&database)
                .run(counterparty, order_id, Answer::Yes, None)
                .await
                .unwrap();
            ReserveSlots::new(&database)
                .run(counterparty, order_id, reservation_id, 100)
                .await
                .unwrap();
        }

        let numbers: Vec<i64> = (1..=100).collect();
        for &order_id in &order_ids {
            make_ready(&pool, order_id, &numbers).await;
        }
        sqlx::query("UPDATE slots SET series = order_id").execute(&pool).await.unwrap();
        sqlx::query("ANALYZE slots").execute(&pool).await.unwrap();

        let filters = [
            FindingFilter::default(),
            FindingFilter {
                order_id: Some(order_ids[7]),
                ..FindingFilter::default()
            },
            FindingFilter {
                series: Some(ScheduleId::new(order_ids[7].value())),
                ..FindingFilter::default()
            },
            FindingFilter {
                counterparty: Some(counterparties[7].clone()),
                ..FindingFilter::default()
            },
            FindingFilter {
                reference: Some("ad-7".to_string()),
                ..FindingFilter::default()
            },
        ];
        let mut indexes = Vec::new();
        for filter in &filters {
            let query = findings_query(filter, Page::new(0, 50)).into_sql();
            let explain = format!("EXPLAIN (GENERIC_PLAN) {}", query.as_str());
            let rows = sqlx::raw_sql(AssertSqlSafe(explain)).fetch_all(&pool).await.unwrap();
            let plan: Vec<String> = rows.iter().map(|row| row.get(0)).collect();
            let used: Vec<String> = plan
                .iter()
                .filter_map(|line| line.split_once(" using ").or_else(|| line.split_once(" on ")))
                .filter_map(|(_, rest)| rest.split_whitespace().next())
                .map(str::to_string)
                .collect();
            indexes.push(used);
        }
        assert_eq!(
            indexes,
            [
                ["slots_posted_seq_key"],
                ["findings_by_order"],
                ["findings_by_series"],
                ["findings_by_counterparty"],
                ["findings_by_ref"]
            ]
        );
    }

    #[sqlx::test]
    async fn schedules_run_at_fire_times_once_after_a_stop_and_never_while_paused(pool: PgPool) {
        let clock = SteppedClock::at_nine();
        let database = database(pool.clone(), &clock).await;
        let john = ClientId::new("john".to_string());
        let long = ScheduleId::new(Uuid::from_u128(1));
        let short = ScheduleId::new(Uuid::from_u128(2));
        let hourly = |active_for: time::Duration| {
            let template = Content::new("{}".to_string(), "{}".to_string());
            ScheduleTerms::new(template, Cron::parse("0 * * * *").unwrap(), active_for)
        };

        PutSchedule::new(&database)
            .run(&john, long, hourly(time::Duration::hours(3)))
            .await
            .unwrap();
        PutSchedule::new(&database)
            .run(&john, short, hourly(time::Duration::minutes(30)))
            .await
            .unwrap();

        for at in [
            datetime!(2026-01-01 9:59 UTC),
            datetime!(2026-01-01 10:00 UTC),
            datetime!(2026-01-01 11:00 UTC),
        ] {
            clock.set(at);
            RunDueSchedules::new(&database).run().await.unwrap();
        }

        clock.set(datetime!(2026-01-01 11:10 UTC));
        PauseSchedule::new(&database).run(&john, short).await.unwrap();

        clock.set(datetime!(2026-01-01 14:20 UTC));
        RunDueSchedules::new(&database).run().await.unwrap();

        clock.set(datetime!(2026-01-01 14:30 UTC));
        ResumeSchedule::new(&database).run(&john, short).await.unwrap();

        clock.set(datetime!(2026-01-01 15:00 UTC));
        RunDueSchedules::new(&database).run().await.unwrap();

        type OrderRow = (
            Uuid,
            Option<Uuid>,
            OffsetDateTime,
            OffsetDateTime,
            Option<String>,
            Option<OffsetDateTime>,
        );
        let orders: Vec<OrderRow> = sqlx::query_as(
            "SELECT id, series, published_at, active_until, ended, ended_at FROM orders ORDER BY position",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let run_order = |schedule: ScheduleId, fire_time: OffsetDateTime| {
            Run::new(schedule, fire_time).order_id().value()
        };
        let cancelled = |at: OffsetDateTime| (Some("cancelled".to_string()), Some(at));
        let expired = |at: OffsetDateTime| (Some("expired".to_string()), Some(at));
        let ended = |order: &OrderRow| (order.4.clone(), order.5);
        assert_eq!(
            orders.iter().map(|order| (order.0, order.1, order.2, order.3)).collect::<Vec<_>>(),
            [
                (
                    run_order(long, datetime!(2026-01-01 10:00 UTC)),
                    Some(long.value()),
                    datetime!(2026-01-01 10:00 UTC),
                    datetime!(2026-01-01 13:00 UTC)
                ),
                (
                    run_order(short, datetime!(2026-01-01 10:00 UTC)),
                    Some(short.value()),
                    datetime!(2026-01-01 10:00 UTC),
                    datetime!(2026-01-01 10:30 UTC)
                ),
                (
                    run_order(long, datetime!(2026-01-01 11:00 UTC)),
                    Some(long.value()),
                    datetime!(2026-01-01 11:00 UTC),
                    datetime!(2026-01-01 14:00 UTC)
                ),
                (
                    run_order(short, datetime!(2026-01-01 11:00 UTC)),
                    Some(short.value()),
                    datetime!(2026-01-01 11:00 UTC),
                    datetime!(2026-01-01 11:30 UTC)
                ),
                (
                    run_order(long, datetime!(2026-01-01 14:00 UTC)),
                    Some(long.value()),
                    datetime!(2026-01-01 14:20 UTC),
                    datetime!(2026-01-01 17:20 UTC)
                ),
                (
                    run_order(long, datetime!(2026-01-01 15:00 UTC)),
                    Some(long.value()),
                    datetime!(2026-01-01 15:00 UTC),
                    datetime!(2026-01-01 18:00 UTC)
                ),
                (
                    run_order(short, datetime!(2026-01-01 15:00 UTC)),
                    Some(short.value()),
                    datetime!(2026-01-01 15:00 UTC),
                    datetime!(2026-01-01 15:30 UTC)
                ),
            ]
        );
        assert_eq!(
            orders.iter().map(ended).collect::<Vec<_>>(),
            [
                cancelled(datetime!(2026-01-01 11:00 UTC)),
                expired(datetime!(2026-01-01 10:30 UTC)),
                expired(datetime!(2026-01-01 14:00 UTC)),
                expired(datetime!(2026-01-01 11:30 UTC)),
                cancelled(datetime!(2026-01-01 15:00 UTC)),
                (None, None),
                (None, None),
            ]
        );
    }

    #[sqlx::test(migrations = false)]
    async fn a_log_from_before_counterparties_reads_as_clients_read_it_now_with_content_kept_as_written(
        pool: PgPool,
    ) {
        super::MIGRATOR.run_to(15, &pool).await.unwrap();
        let old_events = [
            (
                "finder.registered",
                r#"{"id":"jane","title":"Cars","description":null,"registered_at":"2026-01-01T09:00:00.000Z","state":"registered"}"#,
            ),
            (
                "order.published",
                r#"{"order":{"id":"o-1","seeker":"john","content":{"seeker" : "kept"}},"audience":["jane"]}"#,
            ),
            (
                "offer.answered",
                r#"{"order_id":"o-1","finder":"jane","answer":"yes","reason":"a \"finder\": me"}"#,
            ),
            (
                "finding.posted",
                r#"{"order_id":"o-1","n":1,"finder":"jane","seeker":"john","series":null}"#,
            ),
            (
                "schedule.changed",
                r#"{"id":"s-1","seeker":"john","template":{"finder":"kept"}}"#,
            ),
        ];
        for (seq, (kind, data)) in (1..).zip(old_events) {
            sqlx::query(
                "INSERT INTO events (seq, type, at, data, size) \
                 VALUES ($1, $2, '2026-01-01T09:00:00Z', $3::json, octet_length($3))",
            )
            .bind(seq)
            .bind(kind)
            .bind(data)
            .execute(&pool)
            .await
            .unwrap();
        }

        super::MIGRATOR.run(&pool).await.unwrap();

        let rows = sqlx::query("SELECT type, data::text, size FROM events ORDER BY seq")
            .fetch_all(&pool)
            .await
            .unwrap();
        let events: Vec<(String, String, bool)> = rows
            .iter()
            .map(|row| {
                let data: String = row.get(1);
                let size: i32 = row.get(2);
                (row.get(0), data.clone(), size as usize == data.len())
            })
            .collect();
        assert_eq!(
            events,
            [
                (
                    "counterparty.registered".to_string(),
                    r#"{"id":"jane","title":"Cars","description":null,"registered_at":"2026-01-01T09:00:00.000Z","state":"registered"}"#.to_string(),
                    true
                ),
                (
                    "order.published".to_string(),
                    r#"{"order":{"id":"o-1","owner":"john","content":{"seeker" : "kept"}},"audience":["jane"]}"#.to_string(),
                    true
                ),
                (
                    "offer.answered".to_string(),
                    r#"{"order_id":"o-1","counterparty":"jane","answer":"yes","reason":"a \"finder\": me"}"#.to_string(),
                    true
                ),
                (
                    "finding.posted".to_string(),
                    r#"{"order_id":"o-1","n":1,"counterparty":"jane","owner":"john","series":null}"#.to_string(),
                    true
                ),
                (
                    "schedule.changed".to_string(),
                    r#"{"id":"s-1","owner":"john","template":{"finder":"kept"}}"#.to_string(),
                    true
                ),
            ]
        );
    }

    #[sqlx::test(migrations = false)]
    async fn files_with_the_same_bytes_share_the_first_ones_blob_once_upgraded(pool: PgPool) {
        let mut before = Vec::new();
        let mut blobs = Vec::new();
        for migration in MIGRATOR.iter() {
            match migration.version {
                ..18 => before.push(migration.clone()),
                _ => blobs.push(migration.clone()),
            }
        }
        for migration in &before {
            sqlx::raw_sql(migration.sql.clone()).execute(&pool).await.unwrap();
        }

        // two photos the same, one replaced by another since
        sqlx::raw_sql(AssertSqlSafe(format!(
            "SET session_replication_role = replica; \
             INSERT INTO slot_files (file_id, order_id, n, name, folded_name, media_type, size, sha256, \
             uploaded_at, discarded_at) VALUES \
             ('{first}', '{order}', 1, 'a.jpg', 'a.jpg', 'image/jpeg', 5, '{same}', '2026-01-01', NULL), \
             ('{second}', '{order}', 2, 'a.jpg', 'a.jpg', 'image/jpeg', 5, '{same}', '2026-01-02', NULL), \
             ('{gone}', '{order}', 1, 'b.jpg', 'b.jpg', 'image/jpeg', 7, '{other}', '2026-01-01', '2026-01-02'); \
             SET session_replication_role = DEFAULT;",
            first = Uuid::from_u128(1),
            second = Uuid::from_u128(2),
            gone = Uuid::from_u128(3),
            order = Uuid::from_u128(9),
            same = "a".repeat(64),
            other = "b".repeat(64),
        )))
        .execute(&pool)
        .await
        .unwrap();
        for migration in &blobs {
            sqlx::raw_sql(migration.sql.clone()).execute(&pool).await.unwrap();
        }

        let files: Vec<(Uuid, Uuid)> =
            sqlx::query_as("SELECT file_id, blob_id FROM slot_files ORDER BY n")
                .fetch_all(&pool)
                .await
                .unwrap();
        let kept: Vec<(Uuid, i64)> =
            sqlx::query_as("SELECT id, size FROM blobs").fetch_all(&pool).await.unwrap();
        let first = Uuid::from_u128(1);
        assert_eq!(files, [(first, first), (Uuid::from_u128(2), first)]);
        assert_eq!(kept, [(first, 5)]);
    }
}
