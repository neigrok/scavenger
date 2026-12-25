use async_trait::async_trait;
use counterparty::placing::log::Cursor;
use shopper_domain::answer::Answer;
use shopper_domain::batch::Batch;
use shopper_domain::buying::check::Check;
use shopper_domain::buying::kind::{Kind, KindName};
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::seller_answer::SellerAnswer;
use shopper_domain::choosing::choice::Choice;
use shopper_domain::entry::{Entry, EntryNumber};
use shopper_domain::listing::{ItemId, Listing, ListingNumber, Mark};
use shopper_domain::memory::Fact;
use shopper_domain::message::{Message, MessageId};
use shopper_domain::notice::Notice;
use shopper_domain::people::{Person, TelegramId};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::session::{Session, SessionId};
use shopper_domain::task::{Task, TaskId, TaskLiveMessage, TaskShowing};
use shopper_domain::task_report::{ReportNumber, TaskReport};
use shopper_domain::task_search::TaskSearch;
use shopper_domain::watch::{WatchId, WatchSchedule};
use time::OffsetDateTime;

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
pub trait PersonRepository: Send + Sync {
    async fn find(&self, telegram: TelegramId) -> Result<Option<Person>, StoreError>;
    async fn let_in(&self) -> Result<Vec<Person>, StoreError>;
    // those the owner hasn't judged yet
    async fn waiting(&self) -> Result<Vec<Person>, StoreError>;
}

#[async_trait]
pub trait MessageRepository: Send + Sync {
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError>;
}

#[async_trait]
pub trait AnswerRepository: Send + Sync {
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError>;
    async fn undelivered(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError>;
    async fn put(&self, answer: &Answer) -> Result<(), StoreError>;
}

#[async_trait]
pub trait SessionRepository: Send + Sync {
    async fn find(&self, id: SessionId) -> Result<Option<Session>, StoreError>;
}

#[async_trait]
pub trait EntryRepository: Send + Sync {
    async fn chapter(&self, session: SessionId, chapter: u32) -> Result<Vec<Entry>, StoreError>;
    async fn by_session(&self, session: SessionId) -> Result<Vec<Entry>, StoreError>;
    async fn next_number(&self, session: SessionId) -> Result<EntryNumber, StoreError>;
}

#[async_trait]
pub trait NoticeRepository: Send + Sync {
    async fn untaken(&self, session: SessionId) -> Result<Vec<Notice>, StoreError>;
    // what a session was told in words, the first first, whether a turn took it yet or not
    async fn told(&self, session: SessionId) -> Result<Vec<Notice>, StoreError>;
}

#[async_trait]
pub trait FactRepository: Send + Sync {
    async fn facts(&self, person: TelegramId) -> Result<Vec<Fact>, StoreError>;
}

#[async_trait]
pub trait CursorRepository: Send + Sync {
    async fn find(&self) -> Result<Option<Cursor>, StoreError>;
    async fn put(&self, cursor: &Cursor) -> Result<(), StoreError>;
}

#[async_trait]
pub trait TaskRepository: Send + Sync {
    async fn find(&self, id: TaskId) -> Result<Option<Task>, StoreError>;
    async fn open(&self, person: TelegramId) -> Result<Vec<Task>, StoreError>;
    async fn of_person(
        &self,
        person: TelegramId,
        include_ended: bool,
    ) -> Result<Vec<Task>, StoreError>;
    async fn open_count(&self, person: TelegramId) -> Result<usize, StoreError>;
    // tasks not over for good whose session has something unread to wake it, or was left in the middle of a turn
    async fn due(&self) -> Result<Vec<Task>, StoreError>;
    async fn open_all(&self) -> Result<Vec<Task>, StoreError>;
    async fn waking_watch(&self, now: OffsetDateTime) -> Result<Vec<Task>, StoreError>;
    async fn ended_watch(&self, now: OffsetDateTime) -> Result<Vec<Task>, StoreError>;
}

#[async_trait]
pub trait TaskSearchRepository: Send + Sync {
    async fn find(&self, order: OrderId) -> Result<Option<TaskSearch>, StoreError>;
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskSearch>, StoreError>;
    async fn open(&self) -> Result<Vec<TaskSearch>, StoreError>;
}

#[async_trait]
pub trait WatchScheduleRepository: Send + Sync {
    async fn find(&self, id: WatchId) -> Result<Option<WatchSchedule>, StoreError>;
    async fn by_task(&self, task: TaskId) -> Result<Vec<WatchSchedule>, StoreError>;
    async fn unsettled(&self) -> Result<Vec<WatchSchedule>, StoreError>;
    async fn running(&self) -> Result<Vec<WatchSchedule>, StoreError>;
}

#[async_trait]
pub trait ListingRepository: Send + Sync {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Listing>, StoreError>;
    async fn find(
        &self,
        task: TaskId,
        number: ListingNumber,
    ) -> Result<Option<Listing>, StoreError>;
    async fn find_item(&self, task: TaskId, item: ItemId) -> Result<Option<Listing>, StoreError>;
    async fn next_number(&self, task: TaskId) -> Result<ListingNumber, StoreError>;
    async fn count_by_order(
        &self,
        order: OrderId,
    ) -> Result<Vec<(CounterpartyId, usize)>, StoreError>;
    async fn set_mark(
        &self,
        task: TaskId,
        number: ListingNumber,
        mark: Option<Mark>,
    ) -> Result<(), StoreError>;
}

#[async_trait]
pub trait PurchaseRepository: Send + Sync {
    async fn find(&self, task: TaskId) -> Result<Option<Purchase>, StoreError>;
}

#[async_trait]
pub trait ChoiceRepository: Send + Sync {
    async fn find(&self, task: TaskId) -> Result<Option<Choice>, StoreError>;
}

// kinds are looked up once for everybody: they belong to no task
#[async_trait]
pub trait KindRepository: Send + Sync {
    async fn find(&self, name: &KindName) -> Result<Option<Kind>, StoreError>;
    async fn all(&self) -> Result<Vec<Kind>, StoreError>;
}

#[async_trait]
pub trait CheckRepository: Send + Sync {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Check>, StoreError>;
}

#[async_trait]
pub trait SellerAnswerRepository: Send + Sync {
    async fn by_task(&self, task: TaskId) -> Result<Vec<SellerAnswer>, StoreError>;
}

#[async_trait]
pub trait TaskReportRepository: Send + Sync {
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskReport>, StoreError>;
    async fn next_number(&self, task: TaskId) -> Result<ReportNumber, StoreError>;
}

#[async_trait]
pub trait TaskLiveMessageRepository: Send + Sync {
    async fn find_by_message(
        &self,
        message: MessageId,
    ) -> Result<Option<TaskLiveMessage>, StoreError>;
    async fn by_task(&self, task: TaskId) -> Result<Option<TaskLiveMessage>, StoreError>;
    async fn put(&self, live: &TaskLiveMessage) -> Result<(), StoreError>;
    async fn unsettled(&self) -> Result<Vec<TaskLiveMessage>, StoreError>;
    async fn settle(&self, task: TaskId) -> Result<(), StoreError>;
}

#[async_trait]
pub trait TaskShowingRepository: Send + Sync {
    async fn put(&self, showing: &TaskShowing) -> Result<(), StoreError>;
    async fn find(&self, message: MessageId) -> Result<Option<TaskShowing>, StoreError>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    #[error("a person was changed by someone else since they were read")]
    OutdatedPerson(TelegramId),
    #[error("session {0} was changed by someone else since it was read")]
    OutdatedSession(SessionId),
    #[error("task {0} was changed by someone else since it was read")]
    OutdatedTask(TaskId),
    #[error("order {} was changed by someone else since it was read", .0.uuid())]
    OutdatedSearch(OrderId),
    #[error("watch {0} was changed by someone else since it was read")]
    OutdatedWatch(WatchId),
    #[error("the purchase of task {0} was changed by someone else since it was read")]
    OutdatedPurchase(TaskId),
    #[error("the choice of task {0} was changed by someone else since it was read")]
    OutdatedChoice(TaskId),
    #[error("what is known of a {} was changed by someone else since it was read", .0.as_str())]
    OutdatedKind(KindName),
    #[error("message {} is kept already", .0.number().value())]
    KeptMessage(MessageId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl CommitError {
    // something it changes was changed meanwhile: what was decided is decided again from how things are now
    pub fn is_outdated(&self) -> bool {
        match self {
            CommitError::OutdatedPerson(_)
            | CommitError::OutdatedSession(_)
            | CommitError::OutdatedTask(_)
            | CommitError::OutdatedSearch(_)
            | CommitError::OutdatedWatch(_)
            | CommitError::OutdatedPurchase(_)
            | CommitError::OutdatedChoice(_)
            | CommitError::OutdatedKind(_) => true,
            CommitError::KeptMessage(_) | CommitError::Store(_) => false,
        }
    }
}

#[async_trait]
pub trait Batches: Send + Sync {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError>;
}
