use std::sync::Arc;

use async_trait::async_trait;
use broker_actions::repositories::{EventRepository, FinderRepository};
use broker_actions::store::{EventEncoder, Snapshot, StoreError, UnitOfWork};
use broker_domain::batch::{Batch, Write};
use broker_domain::event::{LogId, Seq};
use time::OffsetDateTime;
use tokio::sync::watch;

use crate::event_log::PgEventLog;
use crate::event_repository::PgEventRepository;
use crate::finder_repository::PgFinderRepository;
use crate::pg_transaction::PgTransaction;

pub struct PgUnit {
    transaction: PgTransaction,
    now: OffsetDateTime,
    log_id: LogId,
    events_seq: Seq,
    event_log: PgEventLog,
    events: PgEventRepository,
    finders: PgFinderRepository,
    encoder: Arc<dyn EventEncoder>,
    log_end: Arc<watch::Sender<Seq>>,
}

impl PgUnit {
    pub async fn read(
        transaction: PgTransaction,
        now: OffsetDateTime,
        encoder: Arc<dyn EventEncoder>,
        log_end: Arc<watch::Sender<Seq>>,
    ) -> Result<Self, StoreError> {
        let event_log = PgEventLog::new(transaction.clone());
        let (log_id, events_seq) = event_log.read().await?;

        Ok(Self::new(
            transaction,
            now,
            log_id,
            events_seq,
            encoder,
            log_end,
        ))
    }

    pub async fn write(
        transaction: PgTransaction,
        now: OffsetDateTime,
        encoder: Arc<dyn EventEncoder>,
        log_end: Arc<watch::Sender<Seq>>,
    ) -> Result<Self, StoreError> {
        let event_log = PgEventLog::new(transaction.clone());
        let (log_id, events_seq) = event_log.lock().await?;

        Ok(Self::new(
            transaction,
            now,
            log_id,
            events_seq,
            encoder,
            log_end,
        ))
    }

    fn new(
        transaction: PgTransaction,
        now: OffsetDateTime,
        log_id: LogId,
        events_seq: Seq,
        encoder: Arc<dyn EventEncoder>,
        log_end: Arc<watch::Sender<Seq>>,
    ) -> Self {
        Self {
            event_log: PgEventLog::new(transaction.clone()),
            events: PgEventRepository::new(transaction.clone()),
            finders: PgFinderRepository::new(transaction.clone()),
            transaction,
            now,
            log_id,
            events_seq,
            encoder,
            log_end,
        }
    }
}

impl Snapshot for PgUnit {
    fn now(&self) -> OffsetDateTime {
        self.now
    }

    fn events_seq(&self) -> Seq {
        self.events_seq
    }

    fn log_id(&self) -> LogId {
        self.log_id
    }

    fn finders(&self) -> &dyn FinderRepository {
        &self.finders
    }

    fn events(&self) -> &dyn EventRepository {
        &self.events
    }
}

#[async_trait]
impl UnitOfWork for PgUnit {
    async fn commit(self: Box<Self>, batch: Batch) -> Result<Seq, StoreError> {
        for write in batch.writes() {
            match write {
                Write::NewFinder(finder) => self.finders.insert(finder).await?,
                Write::ChangedFinder(finder) => self.finders.update(finder).await?,
            }
        }

        let mut last_seq = self.events_seq;
        for event in batch.events() {
            last_seq = Seq::new(last_seq.value() + 1);
            let data = self.encoder.encode(event);
            self.events.append(last_seq, event.kind(), self.now, &data).await?;
        }
        if last_seq != self.events_seq {
            self.event_log.advance(last_seq).await?;
        }

        self.transaction.commit().await?;
        self.log_end.send_if_modified(|log_end| {
            let moved = *log_end < last_seq;
            if moved {
                *log_end = last_seq;
            }
            moved
        });

        Ok(last_seq)
    }
}
