use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use broker_actions::store::{Clock, EventEncoder, Snapshot, Store, StoreError, UnitOfWork};
use broker_domain::event::Seq;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgPoolOptions};
use sqlx::{Connection, PgPool};
use tokio::sync::watch;

use crate::event_log::PgEventLog;
use crate::pg_transaction::PgTransaction;
use crate::pg_unit::PgUnit;

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub struct Database {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    encoder: Arc<dyn EventEncoder>,
    log_end: Arc<watch::Sender<Seq>>,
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
        let (_, last_seq) = PgEventLog::new(PgTransaction::new(transaction))
            .read()
            .await
            .map_err(DatabaseError::EventLog)?;

        let (log_end, _) = watch::channel(last_seq);

        Ok(Self {
            pool,
            clock,
            encoder,
            log_end: Arc::new(log_end),
        })
    }

    pub async fn connect(
        url: &str,
        clock: Arc<dyn Clock>,
        encoder: Arc<dyn EventEncoder>,
    ) -> Result<Self, DatabaseError> {
        let options = PgConnectOptions::from_str(url).map_err(DatabaseError::Url)?;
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

        let now = self.clock.now();
        let unit = PgUnit::read(
            PgTransaction::new(transaction),
            now,
            self.encoder.clone(),
            self.log_end.clone(),
        )
        .await?;

        Ok(Box::new(unit))
    }

    async fn write(&self) -> Result<Box<dyn UnitOfWork>, StoreError> {
        let transaction =
            self.pool.begin().await.map_err(|error| StoreError::Database(error.into()))?;

        let unit = PgUnit::write(
            PgTransaction::new(transaction),
            self.clock.now(),
            self.encoder.clone(),
            self.log_end.clone(),
        )
        .await?;

        Ok(Box::new(unit))
    }

    async fn wait_for_events_after(&self, seq: Seq) {
        let mut log_end = self.log_end.subscribe();

        log_end.wait_for(|end| *end > seq).await.ok();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use broker_actions::events::read_events::{LogQuery, ReadEvents};
    use broker_actions::finders::register_finder::RegisterFinder;
    use broker_actions::store::{Clock, EventEncoder, Store};
    use broker_domain::batch::{Batch, Write};
    use broker_domain::client::ClientId;
    use broker_domain::event::{Event, EventKind, Seq};
    use broker_domain::finder::{Finder, FinderState, Profile};
    use sqlx::PgPool;
    use time::OffsetDateTime;
    use time::macros::datetime;
    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

    use super::{Database, MIGRATOR};

    struct FixedClock(OffsetDateTime);

    impl Clock for FixedClock {
        fn now(&self) -> OffsetDateTime {
            self.0
        }
    }

    struct KindOnly;

    impl EventEncoder for KindOnly {
        fn encode(&self, event: &Event) -> String {
            format!("{{\"type\": \"{}\"}}", event.kind().name())
        }
    }

    async fn database(pool: PgPool) -> Database {
        let clock = Arc::new(FixedClock(datetime!(2026-01-01 9:00 UTC)));

        Database::new(pool, clock, Arc::new(KindOnly)).await.unwrap()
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
        let database = Arc::new(database(pool).await);

        let reading = {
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

        let registering: Vec<_> = (1..=20)
            .map(|number| {
                let database = database.clone();
                tokio::spawn(async move {
                    let id = ClientId::new(format!("finder-{number}"));
                    let profile = Profile::new(format!("Finder {number}"), None).unwrap();
                    RegisterFinder::new(&*database).run(&id, profile).await.unwrap();
                })
            })
            .collect();
        for registration in registering {
            registration.await.unwrap();
        }

        let seen = reading.await.unwrap();
        assert_eq!(seen, (1..=20).collect::<Vec<u64>>());
    }

    #[sqlx::test]
    async fn a_waiting_reader_wakes_as_soon_as_an_event_commits(pool: PgPool) {
        let database = database(pool).await;
        let started = Instant::now();

        let running = CancellationToken::new();
        let reader = ReadEvents::new(&database, &running);
        let from_the_start = query_after(0);
        let waiting = reader.run(&from_the_start);
        let registering = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let id = ClientId::new("jane-finder".to_string());
            let profile = Profile::new("Cars in Dubai".to_string(), None).unwrap();
            RegisterFinder::new(&database).run(&id, profile).await.unwrap();
        };
        let (page, ()) = tokio::join!(waiting, registering);

        let seqs: Vec<u64> = page.unwrap().events.iter().map(|event| event.seq().value()).collect();
        assert_eq!(seqs, [1]);
        assert!(started.elapsed() < Duration::from_millis(300));
    }

    #[sqlx::test]
    async fn a_filter_that_matches_nothing_still_moves_the_cursor_past_what_it_skipped(
        pool: PgPool,
    ) {
        let database = database(pool).await;
        let id = ClientId::new("jane-finder".to_string());
        let profile = Profile::new("Cars in Dubai".to_string(), None).unwrap();
        RegisterFinder::new(&database).run(&id, profile).await.unwrap();

        let running = CancellationToken::new();
        let departures_only = LogQuery {
            kinds: vec![EventKind::FinderUnregistered],
            wait: Duration::from_millis(100),
            ..query_after(0)
        };
        let page = ReadEvents::new(&database, &running).run(&departures_only).await.unwrap();

        assert_eq!(page.events, []);
        assert_eq!(page.next_after, Seq::new(1));
    }

    #[sqlx::test]
    async fn a_commit_that_fails_leaves_no_event_and_the_log_end_where_it_was(pool: PgPool) {
        let database = database(pool).await;
        let jane = Finder::new(
            ClientId::new("jane-finder".to_string()),
            Profile::new("Cars in Dubai".to_string(), None).unwrap(),
            datetime!(2026-01-01 9:00 UTC),
            FinderState::Registered,
        );

        let mut twice = Batch::new();
        twice.write(Write::NewFinder(jane.clone()));
        twice.write(Write::NewFinder(jane.clone()));
        twice.record(Event::FinderRegistered(jane));
        let unit = database.write().await.unwrap();
        let committed = unit.commit(twice).await;

        let snapshot = database.read().await.unwrap();
        let events = snapshot.events().list_after(Seq::new(0), &[], 100).await.unwrap();
        assert!(committed.is_err());
        assert_eq!(events, []);
        assert_eq!(snapshot.events_seq(), Seq::new(0));
    }
}
