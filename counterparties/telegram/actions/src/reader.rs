use async_trait::async_trait;
use counterparty::taking::broker::Order;
use counterparty::taking::judge::JudgeError;
use telegram_domain::post::Post;
use telegram_domain::reading::{AdReading, OrderReading};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReaderError {
    #[error("the model is unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("the model declined: {reason}")]
    Declined { reason: String },
    #[error("the model's answer is unusable: {reason}")]
    Unusable { reason: String },
}

// reads posts in any language for what they offer, in English
impl From<ReaderError> for JudgeError {
    fn from(error: ReaderError) -> Self {
        JudgeError::new(&error.to_string())
    }
}

#[async_trait]
pub trait AdReader: Send + Sync {
    async fn read(&self, posts: &[Post]) -> Result<Vec<AdReading>, ReaderError>;
}

#[async_trait]
pub trait OrderReader: Send + Sync {
    async fn read(&self, order: &Order) -> Result<OrderReading, ReaderError>;
}
