use std::time::Duration;

use broker_domain::event::{EventKind, LogId, Seq};
use tokio::time::{Instant, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::repositories::StoredEvent;
use crate::store::{Store, StoreError};

pub struct ReadEvents<'a> {
    store: &'a dyn Store,
    shutdown: &'a CancellationToken,
}

#[derive(Clone, Debug)]
pub struct LogQuery {
    pub after: Seq,
    pub kinds: Vec<EventKind>,
    pub log_id: Option<LogId>,
    pub limit: u64,
    pub wait: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogPage {
    pub events: Vec<StoredEvent>,
    pub next_after: Seq,
    pub log_id: LogId,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadEventsError {
    #[error("the cursor {} is beyond the end of the log, {}", after.value(), last_seq.value())]
    BeyondEnd {
        after: Seq,
        last_seq: Seq,
        log_id: LogId,
    },
    #[error("log_id {} belongs to another database: this log is {}", given.value(), log_id.value())]
    OtherLog {
        given: LogId,
        last_seq: Seq,
        log_id: LogId,
    },
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> ReadEvents<'a> {
    pub fn new(store: &'a dyn Store, shutdown: &'a CancellationToken) -> Self {
        Self { store, shutdown }
    }

    pub async fn run(&self, query: &LogQuery) -> Result<LogPage, ReadEventsError> {
        let deadline = Instant::now() + query.wait;

        let mut snapshot = self.store.read().await?;
        let log_id = snapshot.log_id();
        let last_seq = snapshot.events_seq();

        if let Some(given) = query.log_id
            && given != log_id
        {
            return Err(ReadEventsError::OtherLog {
                given,
                last_seq,
                log_id,
            });
        }

        if query.after > last_seq {
            return Err(ReadEventsError::BeyondEnd {
                after: query.after,
                last_seq,
                log_id,
            });
        }

        let mut cursor = query.after;
        loop {
            let end = snapshot.events_seq();
            let events = snapshot.events().list_after(cursor, &query.kinds, query.limit).await?;
            drop(snapshot);

            if let Some(last) = events.last() {
                let is_full = events.len() as u64 == query.limit;
                let next_after = if is_full { last.seq() } else { end };

                return Ok(LogPage {
                    events,
                    next_after,
                    log_id,
                });
            }

            cursor = end;
            let waiting = timeout_at(deadline, self.store.wait_for_events_after(end));
            let woken = tokio::select! {
                woken = waiting => woken.is_ok(),
                () = self.shutdown.cancelled() => false,
            };
            if !woken {
                return Ok(LogPage {
                    events,
                    next_after: end,
                    log_id,
                });
            }

            snapshot = self.store.read().await?;
        }
    }
}
