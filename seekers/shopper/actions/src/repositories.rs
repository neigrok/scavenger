use async_trait::async_trait;
use seeker::log::Cursor;
use shopper_domain::answer::Answer;
use shopper_domain::card::Card;
use shopper_domain::judgment::{Judgment, Judgments};
use shopper_domain::message::{Message, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::request::{Request, RequestId};
use shopper_domain::sighting::ItemId;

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
    #[error("{0} was put by someone else since it was read")]
    Outdated(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[async_trait]
pub trait RequestRepository: Send + Sync {
    // returns the request as it is kept: one kept before under its id stays as it was
    async fn add(&self, request: &Request) -> Result<Request, StoreError>;

    // a person's own request, and nobody else's
    async fn find(&self, person: TelegramId, id: RequestId) -> Result<Option<Request>, StoreError>;

    async fn by_id(&self, id: RequestId) -> Result<Option<Request>, StoreError>;

    // everyone's requests that haven't ended, oldest first
    async fn all_live(&self) -> Result<Vec<Request>, StoreError>;

    // everyone's requests that are searching, neither paused nor ended, oldest first
    async fn searching(&self) -> Result<Vec<Request>, StoreError>;

    // a person's requests that haven't ended, oldest first
    async fn live(&self, person: TelegramId) -> Result<Vec<Request>, StoreError>;

    // everyone's requests whose latest change the broker is owed, oldest first
    async fn owed(&self) -> Result<Vec<Request>, StoreError>;

    // replaces the request it was read as, and no later one
    async fn put(&self, request: &Request) -> Result<(), PutError>;
}

#[async_trait]
pub trait JudgmentRepository: Send + Sync {
    async fn add(&self, judgment: &Judgment) -> Result<(), StoreError>;

    async fn find(&self, request: RequestId, item: ItemId) -> Result<Option<Judgment>, StoreError>;

    async fn on_requests(&self, requests: &[RequestId]) -> Result<Judgments, StoreError>;

    // the one whose item was seen first, of those on the requests that wait for the judge
    async fn next_to_judge(&self, requests: &[RequestId]) -> Result<Option<Judgment>, StoreError>;

    // the one whose item was seen first, of those on the requests that a card is due for
    async fn next_to_show(&self, requests: &[RequestId]) -> Result<Option<Judgment>, StoreError>;

    // replaces the judgment it was read as, and no later one
    async fn put(&self, judgment: &Judgment) -> Result<(), PutError>;
}

#[async_trait]
pub trait CardRepository: Send + Sync {
    async fn add(&self, card: &Card) -> Result<(), StoreError>;

    async fn find(
        &self,
        person: TelegramId,
        number: MessageNumber,
    ) -> Result<Option<Card>, StoreError>;

    // a person's newest cards, at most `most`, oldest first
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Card>, StoreError>;
}

// how far the shopper has read the broker's log
#[async_trait]
pub trait CursorRepository: Send + Sync {
    async fn find(&self) -> Result<Option<Cursor>, StoreError>;

    async fn put(&self, cursor: &Cursor) -> Result<(), StoreError>;
}
