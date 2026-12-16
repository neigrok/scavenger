use async_trait::async_trait;
use shopper_domain::answer::Answer;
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

    // a person's newest messages, at most `most`, oldest first
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError>;
}

#[async_trait]
pub trait AnswerRepository: Send + Sync {
    async fn add(&self, answer: &Answer) -> Result<(), StoreError>;

    // a person's newest answers, at most `most`, oldest first
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError>;

    // a person's answers not yet sent, oldest first
    async fn unsent(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError>;

    async fn put(&self, answer: &Answer) -> Result<(), StoreError>;
}
