use async_trait::async_trait;
use shopper_domain::answer::Answer;
use shopper_domain::message::Message;
use shopper_domain::people::TelegramId;
use shopper_domain::request::{Request, RequestId};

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

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PutError {
    #[error("request {0} was put by someone else since it was read")]
    Outdated(RequestId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[async_trait]
pub trait RequestRepository: Send + Sync {
    // returns the request as it is kept: one kept before under its id stays as it was
    async fn add(&self, request: &Request) -> Result<Request, StoreError>;

    async fn find(&self, person: TelegramId, id: RequestId) -> Result<Option<Request>, StoreError>;

    // a person's requests that haven't ended, oldest first
    async fn live(&self, person: TelegramId) -> Result<Vec<Request>, StoreError>;

    // everyone's requests whose latest change the broker is owed, oldest first
    async fn owed(&self) -> Result<Vec<Request>, StoreError>;

    // replaces the request it was read as, and no later one
    async fn put(&self, request: &Request) -> Result<(), PutError>;
}
