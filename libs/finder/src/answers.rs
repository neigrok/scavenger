use async_trait::async_trait;
use finder_domain::answer::Answer;

use crate::broker::OrderId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct AnswersError {
    reason: String,
}

impl AnswersError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// the answers the finder gave, kept so an order is read once however often it is offered
#[async_trait]
pub trait Answers<Q>: Send + Sync {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<Q>>, AnswersError>;

    // the first answer kept stands: the broker takes an order's answer once
    async fn keep(&self, order: OrderId, answer: &Answer<Q>) -> Result<(), AnswersError>;
}
