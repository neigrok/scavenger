use async_trait::async_trait;
use counterparty::placing::log::Cursor;
use shopper_domain::answer::Answer;
use shopper_domain::batch::Batch;
use shopper_domain::entry::{Entry, EntryNumber};
use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::market::{Market, SegmentId};
use shopper_domain::memory::Fact;
use shopper_domain::message::{Message, MessageId};
use shopper_domain::notice::Notice;
use shopper_domain::people::{Person, TelegramId};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::session::{Session, SessionId};
use shopper_domain::showing::{LiveMessage, Showing};
use shopper_domain::step::{Step, StepId};
use shopper_domain::task::{Task, TaskId, TaskLiveMessage};
use shopper_domain::task_report::{ReportNumber, TaskReport};
use shopper_domain::task_search::TaskSearch;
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

    // everyone the shopper serves, by name
    async fn let_in(&self) -> Result<Vec<Person>, StoreError>;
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

#[async_trait]
pub trait SessionRepository: Send + Sync {
    async fn find(&self, id: SessionId) -> Result<Option<Session>, StoreError>;
}

#[async_trait]
pub trait EntryRepository: Send + Sync {
    async fn chapter(&self, session: SessionId, chapter: u32) -> Result<Vec<Entry>, StoreError>;

    async fn next_number(&self, session: SessionId) -> Result<EntryNumber, StoreError>;
}

#[async_trait]
pub trait NoticeRepository: Send + Sync {
    async fn untaken(&self, session: SessionId) -> Result<Vec<Notice>, StoreError>;
}

#[async_trait]
pub trait FactRepository: Send + Sync {
    async fn facts(&self, person: TelegramId) -> Result<Vec<Fact>, StoreError>;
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

    async fn working(&self) -> Result<Vec<Task>, StoreError>;

    async fn open_all(&self) -> Result<Vec<Task>, StoreError>;
}

#[async_trait]
pub trait TaskSearchRepository: Send + Sync {
    async fn find(&self, order: OrderId) -> Result<Option<TaskSearch>, StoreError>;

    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskSearch>, StoreError>;

    async fn open(&self) -> Result<Vec<TaskSearch>, StoreError>;
}

#[async_trait]
pub trait ListingRepository: Send + Sync {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Listing>, StoreError>;

    async fn find(
        &self,
        task: TaskId,
        number: ListingNumber,
    ) -> Result<Option<Listing>, StoreError>;

    async fn next_number(&self, task: TaskId) -> Result<ListingNumber, StoreError>;

    async fn count_by_order(
        &self,
        order: OrderId,
    ) -> Result<Vec<(CounterpartyId, usize)>, StoreError>;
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

// each errand comes whole, with every candidate it was ever brought
#[async_trait]
pub trait ErrandRepository: Send + Sync {
    async fn find(&self, id: ErrandId) -> Result<Option<Errand>, StoreError>;

    // a person's errands that still have something to do for them: not answered yet, or watched; oldest first
    async fn open(&self, person: TelegramId) -> Result<Vec<Errand>, StoreError>;

    // a person's newest errands, at most `most`, oldest first
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Errand>, StoreError>;

    // those that time alone may move on by now
    async fn waking(&self, now: OffsetDateTime) -> Result<Vec<ErrandId>, StoreError>;

    // when the next of them is
    async fn next_waking(&self) -> Result<Option<OffsetDateTime>, StoreError>;
}

#[async_trait]
pub trait StepRepository: Send + Sync {
    async fn find(&self, id: StepId) -> Result<Option<Step>, StoreError>;

    // every step that is due or underway
    async fn open(&self) -> Result<Vec<Step>, StoreError>;
}

#[async_trait]
pub trait ShowingRepository: Send + Sync {
    async fn find(&self, message: MessageId) -> Result<Option<Showing>, StoreError>;

    // a person's newest showings, at most `most`, oldest first
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Showing>, StoreError>;

    async fn add(&self, showing: &Showing) -> Result<(), StoreError>;
}

#[async_trait]
pub trait LiveMessageRepository: Send + Sync {
    async fn find(&self, message: MessageId) -> Result<Option<LiveMessage>, StoreError>;

    async fn by_errand(&self, errand: ErrandId) -> Result<Option<LiveMessage>, StoreError>;

    // a person's live messages that are still to be drawn for the last time
    async fn unsettled(&self, person: TelegramId) -> Result<Vec<LiveMessage>, StoreError>;

    // an errand has one at a time: another takes its place
    async fn put(&self, live: &LiveMessage) -> Result<(), StoreError>;
}

// the markets counterparties told, each segment's newest from each counterparty, kept for every errand that names the segment
#[async_trait]
pub trait MarketRepository: Send + Sync {
    async fn by_segments(&self, segments: &[SegmentId]) -> Result<Vec<Market>, StoreError>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    #[error("errand {0} is there already, or was changed by someone else since it was read")]
    OutdatedErrand(ErrandId),
    #[error("step {} was changed by someone else since it was read", .0.uuid())]
    OutdatedStep(StepId),
    // told without their Telegram id, which stays out of the logs
    #[error("a person was changed by someone else since they were read")]
    OutdatedPerson(TelegramId),
    #[error("session {0} was changed by someone else since it was read")]
    OutdatedSession(SessionId),
    #[error("task {0} was changed by someone else since it was read")]
    OutdatedTask(TaskId),
    #[error("order {} was changed by someone else since it was read", .0.uuid())]
    OutdatedSearch(OrderId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// keeps all of a batch or none of it
#[async_trait]
pub trait Batches: Send + Sync {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError>;
}

// how far the shopper has read the broker's log
#[async_trait]
pub trait CursorRepository: Send + Sync {
    async fn find(&self) -> Result<Option<Cursor>, StoreError>;

    async fn put(&self, cursor: &Cursor) -> Result<(), StoreError>;
}
