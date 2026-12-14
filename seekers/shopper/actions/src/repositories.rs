use async_trait::async_trait;
use shopper_domain::message::Message;
use shopper_domain::people::TelegramId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the store can't {doing}: {reason}")]
pub struct StoreError {
    doing: String,
    reason: String,
}

impl StoreError {
    pub fn new(doing: &str, reason: &str) -> Self {
        Self {
            doing: doing.to_owned(),
            reason: reason.to_owned(),
        }
    }
}

#[async_trait]
pub trait MessageRepository: Send + Sync {
    // a message kept before stays as it was: Telegram sends again what the bot didn't confirm
    async fn add(&self, message: &Message) -> Result<(), StoreError>;

    // a person's messages that wait for an answer, in the order they were written
    async fn waiting(&self, person: TelegramId) -> Result<Vec<Message>, StoreError>;

    async fn put_all(&self, messages: &[Message]) -> Result<(), StoreError>;
}
