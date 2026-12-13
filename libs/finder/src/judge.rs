use async_trait::async_trait;
use finder_domain::answer::Answer;

use crate::broker::Order;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct JudgeError {
    reason: String,
}

impl JudgeError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// the finder's own reading of an order: what it would look for, or why it can't serve it. Never sent: the
// answer is kept first, and sent as kept
#[async_trait]
pub trait Judge<Q>: Send + Sync {
    async fn judge(&self, order: &Order) -> Result<Answer<Q>, JudgeError>;
}
