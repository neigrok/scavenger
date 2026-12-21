use std::future::pending;
use std::time::Duration;

use async_trait::async_trait;
use shopper_actions::repositories::{Batches, CommitError};
use shopper_domain::batch::Batch;
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub trait Clock: Send + Sync {
    fn now(&self) -> OffsetDateTime;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

// tells the loops when to look again: at each change of an errand, at a time they name, and at a stop
pub struct Bell<'a> {
    clock: &'a dyn Clock,
    stopping: &'a CancellationToken,
    rung: watch::Sender<()>,
}

impl<'a> Bell<'a> {
    pub fn new(clock: &'a dyn Clock, stopping: &'a CancellationToken) -> Self {
        Self {
            clock,
            stopping,
            rung: watch::Sender::new(()),
        }
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    pub fn ring(&self) {
        self.rung.send_replace(());
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping.is_cancelled()
    }

    pub async fn stopped(&self) {
        self.stopping.cancelled().await;
    }

    // a stop cuts it short
    pub async fn pause(&self, pause: Duration) {
        tokio::select! {
            _ = tokio::time::sleep(pause) => {}
            _ = self.stopped() => {}
        }
    }

    #[allow(dead_code)]
    pub fn listener(&self) -> Listener<'_> {
        Listener {
            bell: self,
            rung: self.rung.subscribe(),
        }
    }
}

// one loop's ear: what changes while the loop looks rings once it is done looking
#[allow(dead_code)]
pub struct Listener<'a> {
    bell: &'a Bell<'a>,
    rung: watch::Receiver<()>,
}

impl Listener<'_> {
    // called before a look: what rang until now will be seen by it
    #[allow(dead_code)]
    pub fn listen_anew(&mut self) {
        self.rung.mark_unchanged();
    }

    #[allow(dead_code)]
    pub async fn ring_or(&mut self, at: Option<OffsetDateTime>) {
        let time = async {
            match at {
                Some(at) => {
                    let left = (at - self.bell.now()).max(time::Duration::ZERO);
                    tokio::time::sleep(left.unsigned_abs()).await;
                }
                None => pending().await,
            }
        };

        tokio::select! {
            _ = self.rung.changed() => {}
            _ = time => {}
            _ = self.bell.stopped() => {}
        }
    }
}

// rings the bell at each batch that is kept
pub struct RingingBatches<'a> {
    batches: &'a dyn Batches,
    bell: &'a Bell<'a>,
}

impl<'a> RingingBatches<'a> {
    pub fn new(batches: &'a dyn Batches, bell: &'a Bell<'a>) -> Self {
        Self { batches, bell }
    }
}

#[async_trait]
impl Batches for RingingBatches<'_> {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        self.batches.commit(batch).await?;

        if !batch.writes().is_empty() {
            self.bell.ring();
        }

        Ok(())
    }
}
