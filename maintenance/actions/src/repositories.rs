use async_trait::async_trait;
use maintenance_domain::batch::Batch;
use maintenance_domain::command::Command;
use maintenance_domain::ids::{ChatMessage, ClientId, QuestionId, SaidId};
use maintenance_domain::question::Question;
use maintenance_domain::said::Said;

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

// a part of a list: how many to pass over, and how many to give at most
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    offset: u32,
    limit: u32,
}

impl Page {
    pub fn new(offset: u32, limit: u32) -> Self {
        Self { offset, limit }
    }

    pub fn offset(self) -> u32 {
        self.offset
    }

    pub fn limit(self) -> u32 {
        self.limit
    }
}

#[async_trait]
pub trait QuestionRepository: Send + Sync {
    async fn find(&self, id: QuestionId) -> Result<Option<Question>, StoreError>;

    // the question a message of the bot shows, answered or not
    async fn shown_as(&self, message: ChatMessage) -> Result<Option<Question>, StoreError>;

    // the questions still waiting for the operator's words, oldest first
    async fn open_for_words(&self) -> Result<Vec<Question>, StoreError>;
}

// what the operator said to each client, until the client has read it
#[async_trait]
pub trait SaidRepository: Send + Sync {
    // oldest first
    async fn waiting(&self, client: &ClientId, page: Page) -> Result<Vec<Said>, StoreError>;

    // nothing once the client has read it
    async fn find(&self, id: SaidId) -> Result<Option<Said>, StoreError>;

    // forgotten already, it is as good as forgotten
    async fn forget(&self, client: &ClientId, id: SaidId) -> Result<(), StoreError>;
}

// the commands the operator may write, each the client's that named it
#[async_trait]
pub trait CommandRepository: Send + Sync {
    async fn all(&self) -> Result<Vec<Command>, StoreError>;

    // a client's commands, in place of those it named before
    async fn put(&self, client: &ClientId, commands: &[Command]) -> Result<(), StoreError>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    #[error("question {} was changed by someone else since it was read", .0.uuid())]
    OutdatedQuestion(QuestionId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// keeps all of a batch or none of it
#[async_trait]
pub trait Batches: Send + Sync {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError>;
}
