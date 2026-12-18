use async_trait::async_trait;
use counterparty::taking::broker::Order;
use counterparty::taking::judge::JudgeError;
use dubizzle_domain::reading::OrderReading;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReaderError {
    #[error("the model is unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("the model declined: {reason}")]
    Declined { reason: String },
    #[error("the model's answer is unusable: {reason}")]
    Unusable { reason: String },
}

impl From<ReaderError> for JudgeError {
    fn from(error: ReaderError) -> Self {
        JudgeError::new(&error.to_string())
    }
}

#[async_trait]
pub trait OrderReader: Send + Sync {
    async fn read(&self, order: &Order) -> Result<OrderReading, ReaderError>;
}
