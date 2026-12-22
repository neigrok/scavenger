use std::time::Duration;

use time::OffsetDateTime;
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

// tells the loops the time, and when to stop
pub struct Bell<'a> {
    clock: &'a dyn Clock,
    stopping: &'a CancellationToken,
}

impl<'a> Bell<'a> {
    pub fn new(clock: &'a dyn Clock, stopping: &'a CancellationToken) -> Self {
        Self { clock, stopping }
    }

    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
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
}
