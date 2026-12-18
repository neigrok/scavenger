use std::sync::atomic::{AtomicBool, Ordering};

use operator::Operator;
use tracing::warn;

// tells the operator of a trouble once, and again only when it comes back after it passed
pub struct Alarm<'a> {
    operator: Option<&'a dyn Operator>,
    raised: AtomicBool,
}

impl<'a> Alarm<'a> {
    pub fn new(operator: Option<&'a dyn Operator>) -> Self {
        Self {
            operator,
            raised: AtomicBool::new(false),
        }
    }

    pub async fn raise(&self, trouble: &str) {
        if self.raised.swap(true, Ordering::Relaxed) {
            return;
        }

        let Some(operator) = self.operator else {
            return;
        };
        if let Err(error) = operator.tell(trouble).await {
            warn!(%error, "the operator can't be told of a trouble");
        }
    }

    pub fn clear(&self) {
        self.raised.store(false, Ordering::Relaxed);
    }
}
