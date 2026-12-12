use std::sync::{Arc, Mutex, PoisonError};

use broker_actions::store::Clock;
use time::OffsetDateTime;

pub struct ForwardClock {
    clock: Arc<dyn Clock>,
    latest: Mutex<OffsetDateTime>,
}

impl ForwardClock {
    pub fn new(clock: Arc<dyn Clock>, latest: OffsetDateTime) -> Self {
        Self {
            clock,
            latest: Mutex::new(latest),
        }
    }
}

impl Clock for ForwardClock {
    fn now(&self) -> OffsetDateTime {
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.clock.now().max(*latest);
        *latest = now;

        now
    }
}
