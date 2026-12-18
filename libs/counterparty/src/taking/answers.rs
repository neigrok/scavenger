use async_trait::async_trait;
use counterparty_domain::answer::Answer;

use crate::taking::broker::OrderId;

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

// the answers the counterparty gave, kept so an order is read once however often it is offered
#[async_trait]
pub trait Answers<Q>: Send + Sync {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<Q>>, AnswersError>;

    // the first answer kept stands: the broker takes an order's answer once
    async fn keep(&self, order: OrderId, answer: &Answer<Q>) -> Result<(), AnswersError>;
}

// for a counterparty that reads no order with a model: judged again, an order gets the same answer, so none need be kept
pub struct NoneKept;

#[async_trait]
impl<Q: Sync> Answers<Q> for NoneKept {
    async fn kept(&self, _: OrderId) -> Result<Option<Answer<Q>>, AnswersError> {
        Ok(None)
    }

    async fn keep(&self, _: OrderId, _: &Answer<Q>) -> Result<(), AnswersError> {
        Ok(())
    }
}
