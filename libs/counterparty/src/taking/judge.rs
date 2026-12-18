use async_trait::async_trait;
use counterparty_domain::answer::Answer;

use crate::taking::broker::{Order, Wanted};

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

// the counterparty's own reading of an order: what it would look for, or why it can't serve it. Never sent: the
// answer is kept first, and sent as kept
#[async_trait]
pub trait Judge<Q>: Send + Sync {
    // what it answers orders with: one that wants anything else is answered no, unread
    fn brings(&self) -> &'static [Wanted];

    async fn judge(&self, order: &Order) -> Result<Answer<Q>, JudgeError>;
}
