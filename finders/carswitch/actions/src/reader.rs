use async_trait::async_trait;
use carswitch_domain::catalogue::Catalogue;
use carswitch_domain::reading::Reading;
use finder::broker::Order;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReaderError {
    #[error("the model is unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("the model declined: {reason}")]
    Declined { reason: String },
    #[error("the model's answer is unusable: {reason}")]
    Unusable { reason: String },
}

#[async_trait]
pub trait OrderReader: Send + Sync {
    async fn read(&self, order: &Order, catalogue: &Catalogue) -> Result<Reading, ReaderError>;
}
