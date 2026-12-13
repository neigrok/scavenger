use async_trait::async_trait;
use carswitch_domain::answer::Answer;
use finder::broker::OrderId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the answers could not be kept: {reason}")]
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

#[async_trait]
pub trait Answers: Send + Sync {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer>, AnswersError>;

    async fn keep(&self, order: OrderId, answer: &Answer) -> Result<(), AnswersError>;
}
