use std::collections::{HashMap, VecDeque};

use async_trait::async_trait;
use counterparty::placing::log::Cursor;
use shopper_domain::answer::{Answer, Delivery, Reaction};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::candidate::{Candidate, CandidateNumber};
use shopper_domain::entry::{Entry, EntryNumber};
use shopper_domain::errand::{Errand, ErrandId, TurnId};
use shopper_domain::goal::{Goal, NewWant, Terms};
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::market::{Market, SegmentId};
use shopper_domain::memory::Fact;
use shopper_domain::message::{Message, MessageId, MessageNumber};
use shopper_domain::notice::{Notice, NoticeId};
use shopper_domain::people::{Access, Person, TelegramId};
use shopper_domain::picks::{Ending, Fit, Glance, Pick, Picks};
use shopper_domain::progress::Progress;
use shopper_domain::search::OrderId;
use shopper_domain::session::{Session, SessionId};
use shopper_domain::showing::{LiveMessage, Showing};
use shopper_domain::step::{Step, StepId, StepState};
use shopper_domain::task::{Task, TaskId, TaskLiveMessage};
use shopper_domain::task_report::{ReportNumber, TaskReport};
use shopper_domain::task_search::TaskSearch;
use shopper_domain::transcript::Line;
use shopper_domain::watch::Round;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::Mutex;

use crate::agent::{Agent, AgentError, Briefing, Said};
use crate::chat::{Chat, ChatError, GroupId, Photo, PressId, TaskLive};
use crate::models::{Case, Comparer, ModelError, Sifter};
use crate::owner::{Owner, OwnerError};
use crate::repositories::{
    AnswerRepository, Batches, CommitError, CursorRepository, EntryRepository, ErrandRepository,
    FactRepository, ListingRepository, LiveMessageRepository, MarketRepository, MessageRepository,
    NoticeRepository, PersonRepository, SessionRepository, ShowingRepository, StepRepository,
    StoreError, TaskLiveMessageRepository, TaskReportRepository, TaskRepository,
    TaskSearchRepository,
};

// a person's n-th errand, named by what it looks for, with a want for each of these
pub fn errand(person: i64, nth: u32, wants: &[&str]) -> Errand {
    let person = TelegramId::new(person);
    let turn = TurnId::new(MessageId::new(
        TelegramId::new(1),
        person,
        MessageNumber::new(8),
    ));
    let started_at = datetime!(2026-01-01 10:00 UTC);

    let title = wants.join(" or ");
    let wants = wants
        .iter()
        .map(|want| NewWant::new(want, Terms::new(&format!(r#"{{"want":"{want}"}}"#))))
        .collect::<Vec<_>>();
    let Ok(goal) = Goal::new(&title, "", &wants, &[], Vec::new(), "") else {
        unreachable!("an errand has a want");
    };

    Errand::new(turn.errand(nth), person, goal, started_at)
}

// keeps a message once by its id, in the order kept, as the store does
#[derive(Default)]
pub struct FakeMessages {
    kept: Mutex<Vec<Message>>,
}

impl FakeMessages {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl MessageRepository for FakeMessages {
    async fn add(&self, message: &Message) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        if kept.iter().all(|other| other.id() != message.id()) {
            kept.push(message.clone());
        }

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError> {
        let kept = self.kept.lock().await;
        let mine =
            kept.iter().filter(|message| message.id().person() == person).collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }
}

// keeps an answer once by the newest message it read, in the order kept, as the store does
#[derive(Default)]
pub struct FakeAnswers {
    kept: Mutex<Vec<Answer>>,
}

impl FakeAnswers {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl AnswerRepository for FakeAnswers {
    async fn add(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        if kept.iter().any(|other| other.answering() == answer.answering()) {
            let number = answer.answering().number().value();
            let reason = format!("message {number} is answered already");
            return Err(StoreError::new("keep an answer", &reason));
        }

        kept.push(answer.clone());

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.iter().filter(|answer| answer.answering().person() == person);
        let mine = mine.collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }

    async fn unsent(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.iter().filter(|answer| answer.answering().person() == person);

        Ok(mine.filter(|answer| answer.delivery() == Delivery::Unsent).cloned().collect())
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        let at = kept.iter().position(|other| other.answering() == answer.answering());

        match at {
            Some(at) => kept[at] = answer.clone(),
            None => kept.push(answer.clone()),
        }

        Ok(())
    }
}

#[derive(Default)]
struct Kept {
    errands: Vec<Errand>,
    steps: Vec<Step>,
    showings: Vec<Showing>,
    live_messages: Vec<LiveMessage>,
    markets: Vec<Market>,
    people: Vec<Person>,
    sessions: Vec<Session>,
    entries: Vec<Entry>,
    notices: Vec<Notice>,
    answers: Vec<Answer>,
    facts: Vec<Fact>,
    tasks: Vec<Task>,
    searches: Vec<TaskSearch>,
    listings: Vec<Listing>,
    reports: Vec<TaskReport>,
    task_live_messages: Vec<TaskLiveMessage>,
    // what someone else commits just before the next commit
    ahead: Option<Batch>,
}

// the store's tables of errands and all that belongs to them, in one, since a batch is kept in all of them at once
#[derive(Default)]
pub struct FakeErrands {
    kept: Mutex<Kept>,
}

impl FakeErrands {
    pub fn new() -> Self {
        Self::default()
    }

    // the next commit finds this one made before it
    pub async fn commit_before_next(&self, batch: Batch) {
        self.kept.lock().await.ahead = Some(batch);
    }

    pub async fn steps(&self) -> Vec<Step> {
        self.kept.lock().await.steps.clone()
    }

    pub async fn live_messages(&self) -> Vec<LiveMessage> {
        self.kept.lock().await.live_messages.clone()
    }

    pub async fn entries(&self) -> Vec<Entry> {
        self.kept.lock().await.entries.clone()
    }

    pub async fn notices(&self) -> Vec<Notice> {
        self.kept.lock().await.notices.clone()
    }

    pub async fn facts(&self) -> Vec<Fact> {
        self.kept.lock().await.facts.clone()
    }

    pub async fn answers(&self) -> Vec<Answer> {
        self.kept.lock().await.answers.clone()
    }

    pub async fn tasks(&self) -> Vec<Task> {
        self.kept.lock().await.tasks.clone()
    }

    pub async fn searches(&self) -> Vec<TaskSearch> {
        self.kept.lock().await.searches.clone()
    }

    pub async fn listings(&self) -> Vec<Listing> {
        self.kept.lock().await.listings.clone()
    }

    pub async fn reports(&self) -> Vec<TaskReport> {
        self.kept.lock().await.reports.clone()
    }

    pub async fn task_live_messages(&self) -> Vec<TaskLiveMessage> {
        self.kept.lock().await.task_live_messages.clone()
    }
}

#[async_trait]
impl ErrandRepository for FakeErrands {
    async fn find(&self, id: ErrandId) -> Result<Option<Errand>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.errands.iter().find(|errand| errand.id() == id).cloned())
    }

    async fn open(&self, person: TelegramId) -> Result<Vec<Errand>, StoreError> {
        let kept = self.kept.lock().await;
        let open = kept.errands.iter().filter(|errand| errand.person() == person);

        let open = open.filter(|errand| errand.is_open() || errand.is_watched());

        Ok(open.cloned().collect())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Errand>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.errands.iter().filter(|errand| errand.person() == person);
        let mine = mine.collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }

    async fn waking(&self, now: OffsetDateTime) -> Result<Vec<ErrandId>, StoreError> {
        let kept = self.kept.lock().await;
        let waking = kept.errands.iter().filter(|errand| errand.wakes_at() <= Some(now));

        Ok(waking.filter(|errand| errand.wakes_at().is_some()).map(Errand::id).collect())
    }

    async fn next_waking(&self) -> Result<Option<OffsetDateTime>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.errands.iter().filter_map(Errand::wakes_at).min())
    }
}

#[async_trait]
impl StepRepository for FakeErrands {
    async fn find(&self, id: StepId) -> Result<Option<Step>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.steps.iter().find(|step| step.id() == id).cloned())
    }

    async fn open(&self) -> Result<Vec<Step>, StoreError> {
        let kept = self.kept.lock().await;
        let open = kept.steps.iter().filter(|step| match step.state() {
            StepState::Due | StepState::Underway => true,
            StepState::Done | StepState::Failed => false,
        });

        Ok(open.cloned().collect())
    }
}

#[async_trait]
impl ShowingRepository for FakeErrands {
    async fn find(&self, message: MessageId) -> Result<Option<Showing>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.showings.iter().find(|showing| showing.message() == message).cloned())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Showing>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.showings.iter().filter(|showing| showing.message().person() == person);
        let mine = mine.collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }

    async fn add(&self, showing: &Showing) -> Result<(), StoreError> {
        self.kept.lock().await.showings.push(showing.clone());

        Ok(())
    }
}

#[async_trait]
impl LiveMessageRepository for FakeErrands {
    async fn find(&self, message: MessageId) -> Result<Option<LiveMessage>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.live_messages.iter().find(|live| live.message() == message).copied())
    }

    async fn by_errand(&self, errand: ErrandId) -> Result<Option<LiveMessage>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.live_messages.iter().find(|live| live.errand() == errand).copied())
    }

    async fn unsettled(&self, person: TelegramId) -> Result<Vec<LiveMessage>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.live_messages.iter().filter(|live| live.message().person() == person);

        Ok(mine.filter(|live| !live.is_settled()).copied().collect())
    }

    async fn put(&self, live: &LiveMessage) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        let at = kept.live_messages.iter().position(|other| other.errand() == live.errand());

        match at {
            Some(at) => kept.live_messages[at] = *live,
            None => kept.live_messages.push(*live),
        }

        Ok(())
    }
}

#[async_trait]
impl MarketRepository for FakeErrands {
    async fn by_segments(&self, segments: &[SegmentId]) -> Result<Vec<Market>, StoreError> {
        let kept = self.kept.lock().await;
        let markets = kept.markets.iter().filter(|market| segments.contains(&market.segment()));

        Ok(markets.cloned().collect())
    }
}

#[async_trait]
impl PersonRepository for FakeErrands {
    async fn find(&self, telegram: TelegramId) -> Result<Option<Person>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.people.iter().find(|person| person.telegram() == telegram).cloned())
    }

    async fn let_in(&self) -> Result<Vec<Person>, StoreError> {
        let kept = self.kept.lock().await;
        let mut let_in = kept
            .people
            .iter()
            .filter(|person| person.access() == Access::LetIn)
            .cloned()
            .collect::<Vec<_>>();
        let_in.sort_by(|one, other| one.name().cmp(other.name()));

        Ok(let_in)
    }
}

#[async_trait]
impl TaskRepository for FakeErrands {
    async fn find(&self, id: TaskId) -> Result<Option<Task>, StoreError> {
        Ok(self.kept.lock().await.tasks.iter().find(|task| task.id() == id).cloned())
    }

    async fn open(&self, person: TelegramId) -> Result<Vec<Task>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept
            .tasks
            .iter()
            .filter(|task| {
                task.person() == person
                    && matches!(
                        task.state(),
                        shopper_domain::task::TaskState::Working
                            | shopper_domain::task::TaskState::Waiting
                    )
            })
            .cloned()
            .collect())
    }

    async fn of_person(
        &self,
        person: TelegramId,
        include_ended: bool,
    ) -> Result<Vec<Task>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept
            .tasks
            .iter()
            .filter(|task| task.person() == person && (include_ended || !task.state().is_ended()))
            .cloned()
            .collect())
    }

    async fn open_count(&self, person: TelegramId) -> Result<usize, StoreError> {
        Ok(<Self as TaskRepository>::open(self, person).await?.len())
    }

    async fn open_all(&self) -> Result<Vec<Task>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .tasks
            .iter()
            .filter(|task| {
                matches!(
                    task.state(),
                    shopper_domain::task::TaskState::Working
                        | shopper_domain::task::TaskState::Waiting
                )
            })
            .cloned()
            .collect())
    }

    async fn working(&self) -> Result<Vec<Task>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .tasks
            .iter()
            .filter(|task| task.state() == shopper_domain::task::TaskState::Working)
            .cloned()
            .collect())
    }
}

#[async_trait]
impl TaskSearchRepository for FakeErrands {
    async fn find(&self, order: OrderId) -> Result<Option<TaskSearch>, StoreError> {
        Ok(self.kept.lock().await.searches.iter().find(|search| search.order() == order).cloned())
    }

    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskSearch>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .searches
            .iter()
            .filter(|search| search.task() == task)
            .cloned()
            .collect())
    }

    async fn open(&self) -> Result<Vec<TaskSearch>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .searches
            .iter()
            .filter(|search| search.is_open())
            .cloned()
            .collect())
    }
}

#[async_trait]
impl ListingRepository for FakeErrands {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Listing>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .listings
            .iter()
            .filter(|listing| listing.task() == task)
            .cloned()
            .collect())
    }

    async fn find(
        &self,
        task: TaskId,
        number: ListingNumber,
    ) -> Result<Option<Listing>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .listings
            .iter()
            .find(|listing| listing.task() == task && listing.number() == number)
            .cloned())
    }

    async fn next_number(&self, task: TaskId) -> Result<ListingNumber, StoreError> {
        let kept = self.kept.lock().await;
        let last = kept
            .listings
            .iter()
            .filter(|listing| listing.task() == task)
            .map(|listing| listing.number().value())
            .max()
            .unwrap_or(0);
        Ok(ListingNumber::new(last + 1))
    }

    async fn count_by_order(
        &self,
        order: OrderId,
    ) -> Result<Vec<(shopper_domain::search::CounterpartyId, usize)>, StoreError> {
        let kept = self.kept.lock().await;
        let mut counts: std::collections::BTreeMap<_, usize> = std::collections::BTreeMap::new();
        for listing in kept.listings.iter().filter(|listing| listing.place().order() == order) {
            *counts.entry(listing.counterparty().clone()).or_default() += 1;
        }
        Ok(counts.into_iter().collect())
    }
}

#[async_trait]
impl TaskReportRepository for FakeErrands {
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskReport>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .reports
            .iter()
            .filter(|report| report.task() == task)
            .cloned()
            .collect())
    }

    async fn next_number(&self, task: TaskId) -> Result<ReportNumber, StoreError> {
        let kept = self.kept.lock().await;
        let last = kept
            .reports
            .iter()
            .filter(|report| report.task() == task)
            .map(|report| report.number().value())
            .max()
            .unwrap_or(0);
        Ok(ReportNumber::new(last + 1))
    }
}

#[async_trait]
impl TaskLiveMessageRepository for FakeErrands {
    async fn find_by_message(
        &self,
        message: MessageId,
    ) -> Result<Option<TaskLiveMessage>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .task_live_messages
            .iter()
            .find(|live| live.message() == message)
            .copied())
    }

    async fn by_task(&self, task: TaskId) -> Result<Option<TaskLiveMessage>, StoreError> {
        Ok(self
            .kept
            .lock()
            .await
            .task_live_messages
            .iter()
            .find(|live| live.task() == task)
            .copied())
    }

    async fn put(&self, live: &TaskLiveMessage) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        match kept.task_live_messages.iter().position(|other| other.task() == live.task()) {
            Some(at) => kept.task_live_messages[at] = *live,
            None => kept.task_live_messages.push(*live),
        }
        Ok(())
    }

    async fn unsettled(&self) -> Result<Vec<TaskLiveMessage>, StoreError> {
        Ok(self.kept.lock().await.task_live_messages.clone())
    }

    async fn settle(&self, task: TaskId) -> Result<(), StoreError> {
        self.kept.lock().await.task_live_messages.retain(|live| live.task() != task);
        Ok(())
    }
}

#[async_trait]
impl AnswerRepository for FakeErrands {
    async fn add(&self, answer: &Answer) -> Result<(), StoreError> {
        self.kept.lock().await.answers.push(answer.clone());
        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept
            .answers
            .iter()
            .filter(|answer| answer.answering().person() == person)
            .collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);
        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }

    async fn unsent(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept
            .answers
            .iter()
            .filter(|answer| {
                answer.answering().person() == person && answer.delivery() == Delivery::Unsent
            })
            .cloned()
            .collect())
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        match kept.answers.iter().position(|other| other.answering() == answer.answering()) {
            Some(at) => kept.answers[at] = answer.clone(),
            None => kept.answers.push(answer.clone()),
        }
        Ok(())
    }
}

#[async_trait]
impl SessionRepository for FakeErrands {
    async fn find(&self, id: SessionId) -> Result<Option<Session>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept.sessions.iter().find(|session| session.id() == id).cloned())
    }
}

#[async_trait]
impl EntryRepository for FakeErrands {
    async fn chapter(&self, session: SessionId, chapter: u32) -> Result<Vec<Entry>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept
            .entries
            .iter()
            .filter(|entry| entry.session() == session && entry.chapter() == chapter)
            .cloned()
            .collect())
    }

    async fn next_number(&self, session: SessionId) -> Result<EntryNumber, StoreError> {
        let kept = self.kept.lock().await;
        let last = kept
            .entries
            .iter()
            .filter(|entry| entry.session() == session)
            .map(|entry| entry.number().value())
            .max()
            .unwrap_or(0);

        Ok(EntryNumber::new(last + 1))
    }
}

#[async_trait]
impl NoticeRepository for FakeErrands {
    async fn untaken(&self, session: SessionId) -> Result<Vec<Notice>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept
            .notices
            .iter()
            .filter(|notice| notice.session() == session && notice.turn().is_none())
            .cloned()
            .collect())
    }
}

#[async_trait]
impl FactRepository for FakeErrands {
    async fn facts(&self, person: TelegramId) -> Result<Vec<Fact>, StoreError> {
        let kept = self.kept.lock().await;
        Ok(kept.facts.iter().filter(|fact| fact.person() == person).cloned().collect())
    }
}

#[async_trait]
impl Batches for FakeErrands {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        let mut kept = self.kept.lock().await;

        if let Some(ahead) = kept.ahead.take() {
            kept.commit(&ahead)?;
        }

        kept.commit(batch)
    }
}

impl Kept {
    // every version is compared before anything is written, as a transaction that fails keeps nothing
    fn commit(&mut self, batch: &Batch) -> Result<(), CommitError> {
        for write in batch.writes() {
            match write {
                Write::NewErrand(errand) => {
                    if self.errands.iter().any(|kept| kept.id() == errand.id()) {
                        return Err(CommitError::OutdatedErrand(errand.id()));
                    }
                }
                Write::ChangedErrand(errand) => {
                    let kept = self.errands.iter().find(|kept| kept.id() == errand.id());
                    if kept.is_none_or(|kept| kept.version() + 1 != errand.version()) {
                        return Err(CommitError::OutdatedErrand(errand.id()));
                    }
                }
                Write::ChangedStep(step) => {
                    let kept = self.steps.iter().find(|kept| kept.id() == step.id());
                    if kept.is_none_or(|kept| kept.version() + 1 != step.version()) {
                        return Err(CommitError::OutdatedStep(step.id()));
                    }
                }
                Write::UnneededStep(step) => {
                    let kept = self.steps.iter().find(|kept| kept.id() == step.id());
                    if kept.is_none_or(|kept| kept.version() != step.version()) {
                        return Err(CommitError::OutdatedStep(step.id()));
                    }
                }
                Write::ChangedPerson(person) => {
                    let kept = self.people.iter().find(|kept| kept.telegram() == person.telegram());
                    if kept.is_none_or(|kept| kept.version() + 1 != person.version()) {
                        return Err(CommitError::OutdatedPerson(person.telegram()));
                    }
                }
                Write::NewSession(_) => {}
                Write::ChangedSession(session) => {
                    let kept = self.sessions.iter().find(|kept| kept.id() == session.id());
                    if kept.is_none_or(|kept| kept.version() + 1 != session.version()) {
                        return Err(CommitError::OutdatedSession(session.id()));
                    }
                }
                Write::NewTask(_)
                | Write::NewSearch(_)
                | Write::Listing(_)
                | Write::TaskReport(_) => {}
                Write::ChangedTask(task) => {
                    let kept = self.tasks.iter().find(|kept| kept.id() == task.id());
                    if kept.is_none_or(|kept| kept.version() + 1 != task.version()) {
                        return Err(CommitError::OutdatedTask(task.id()));
                    }
                }
                Write::ChangedSearch(search) => {
                    let kept = self.searches.iter().find(|kept| kept.order() == search.order());
                    if kept.is_none_or(|kept| kept.version() + 1 != search.version()) {
                        return Err(CommitError::OutdatedSearch(search.order()));
                    }
                }
                Write::Candidate { .. }
                | Write::NeededStep(_)
                | Write::Showing(_)
                | Write::Market(_)
                | Write::NewPerson(_)
                | Write::Entry(_)
                | Write::Answer(_)
                | Write::Notice(_)
                | Write::TakenNotice(_)
                | Write::RememberedFact(_)
                | Write::ForgottenFact { .. } => {}
            }
        }

        for write in batch.writes() {
            match write {
                Write::NewErrand(errand) => self.errands.push(errand.clone()),
                Write::ChangedErrand(errand) => {
                    self.errands
                        .iter_mut()
                        .filter(|kept| kept.id() == errand.id())
                        .for_each(|kept| *kept = errand.clone());
                }
                // an errand is kept whole here, its candidates with it
                Write::Candidate { .. } => {}
                Write::NeededStep(step) => {
                    if self.steps.iter().all(|kept| kept.id() != step.id()) {
                        self.steps.push(step.clone());
                    }
                }
                Write::ChangedStep(step) => {
                    self.steps
                        .iter_mut()
                        .filter(|kept| kept.id() == step.id())
                        .for_each(|kept| *kept = step.clone());
                }
                Write::UnneededStep(step) => self.steps.retain(|kept| kept.id() != step.id()),
                Write::Showing(showing) => self.showings.push(showing.clone()),
                Write::Market(market) => {
                    let is_same = |kept: &Market| {
                        kept.segment() == market.segment()
                            && kept.counterparty() == market.counterparty()
                    };
                    let is_outdated = self
                        .markets
                        .iter()
                        .any(|kept| is_same(kept) && kept.told_at() > market.told_at());

                    if !is_outdated {
                        self.markets.retain(|kept| !is_same(kept));
                        self.markets.push(market.clone());
                    }
                }
                Write::NewPerson(person) => {
                    if self.people.iter().all(|kept| kept.telegram() != person.telegram()) {
                        self.people.push(person.clone());
                    }
                }
                Write::ChangedPerson(person) => {
                    self.people
                        .iter_mut()
                        .filter(|kept| kept.telegram() == person.telegram())
                        .for_each(|kept| *kept = person.clone());
                }
                Write::NewSession(session) => {
                    if self.sessions.iter().all(|kept| kept.id() != session.id()) {
                        self.sessions.push(session.clone());
                    }
                }
                Write::ChangedSession(session) => {
                    self.sessions
                        .iter_mut()
                        .filter(|kept| kept.id() == session.id())
                        .for_each(|kept| *kept = session.clone());
                }
                Write::Entry(entry) => self.entries.push(entry.clone()),
                Write::Answer(answer) => self.answers.push(answer.clone()),
                Write::Notice(notice) => {
                    let id = NoticeId::new(self.notices.len() as i64 + 1);
                    self.notices.push(Notice::restored(
                        id,
                        notice.session(),
                        notice.text(),
                        notice.kind(),
                        notice.task(),
                        notice.wakes(),
                        None,
                        notice.kept_at(),
                    ));
                }
                Write::TakenNotice(taken) => {
                    self.notices
                        .iter_mut()
                        .filter(|notice| notice.id() == taken.id())
                        .for_each(|notice| *notice = taken.clone());
                }
                Write::RememberedFact(fact) => {
                    self.facts.retain(|kept| {
                        !(kept.person() == fact.person() && kept.text() == fact.text())
                    });
                    self.facts.push(fact.clone());
                }
                Write::ForgottenFact { person, text } => {
                    self.facts.retain(|kept| !(kept.person() == *person && kept.text() == text));
                }
                Write::NewTask(task) => {
                    if self.tasks.iter().all(|kept| kept.id() != task.id()) {
                        self.tasks.push(task.clone());
                    }
                }
                Write::ChangedTask(task) => {
                    self.tasks
                        .iter_mut()
                        .filter(|kept| kept.id() == task.id())
                        .for_each(|kept| *kept = task.clone());
                }
                Write::NewSearch(search) => {
                    if self.searches.iter().all(|kept| kept.order() != search.order()) {
                        self.searches.push(search.clone());
                    }
                }
                Write::ChangedSearch(search) => {
                    self.searches
                        .iter_mut()
                        .filter(|kept| kept.order() == search.order())
                        .for_each(|kept| *kept = search.clone());
                }
                Write::Listing(listing) => {
                    if self.listings.iter().all(|kept| {
                        !(kept.task() == listing.task() && kept.item() == listing.item())
                    }) {
                        self.listings.push(listing.clone());
                    }
                }
                Write::TaskReport(report) => {
                    if self.reports.iter().all(|kept| {
                        !(kept.task() == report.task() && kept.number() == report.number())
                    }) {
                        self.reports.push(report.clone());
                    }
                }
            }
        }

        Ok(())
    }
}

// bot 1, by what it was made to do, a line each; what it sends is numbered from 501, and what it is told to fail at
// first fails in turn
#[derive(Default)]
pub struct FakeChat {
    done: Mutex<Vec<String>>,
    sent: Mutex<i64>,
    failures: Mutex<VecDeque<ChatError>>,
}

impl FakeChat {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn fail_next(&self, failure: ChatError) {
        self.failures.lock().await.push_back(failure);
    }

    pub async fn done(&self) -> Vec<String> {
        self.done.lock().await.clone()
    }

    async fn act(&self, act: String) -> Result<(), ChatError> {
        if let Some(failure) = self.failures.lock().await.pop_front() {
            return Err(failure);
        }
        self.done.lock().await.push(act);

        Ok(())
    }

    async fn send(&self, to: TelegramId, sent: String) -> Result<MessageId, ChatError> {
        self.act(sent).await?;

        let mut sent = self.sent.lock().await;
        *sent += 1;

        Ok(MessageId::new(
            self.bot(),
            to,
            MessageNumber::new(500 + *sent),
        ))
    }

    fn candidate(candidate: &Candidate, photos: &HashMap<CandidateNumber, Photo>) -> String {
        let title = candidate.find().title();
        let photo = photos.get(&candidate.number()).map_or("no photo", Photo::name);

        format!("{title} ({photo})")
    }
}

#[async_trait]
impl Chat for FakeChat {
    fn bot(&self) -> TelegramId {
        TelegramId::new(1)
    }

    async fn say(&self, to: TelegramId, text: &str) -> Result<MessageId, ChatError> {
        self.send(to, format!("to {to}: {text}")).await
    }

    async fn react(&self, message: MessageId, reaction: Reaction) -> Result<(), ChatError> {
        let number = message.number().value();

        self.act(format!(
            "{} on {number} of {}",
            reaction.emoji(),
            message.person()
        ))
        .await
    }

    async fn show_progress(
        &self,
        to: TelegramId,
        progress: &Progress,
    ) -> Result<MessageId, ChatError> {
        let title = progress.title();
        let found = progress.found();

        let phase = progress.phase();

        self.send(to, format!("to {to}: {title}, {phase:?}, {found} found")).await
    }

    async fn redraw_progress(
        &self,
        live: &LiveMessage,
        progress: &Progress,
    ) -> Result<(), ChatError> {
        let message = live.message().number().value();
        let title = progress.title();
        let found = progress.found();

        self.act(format!(
            "{message} now: {title}, {:?}, {found} found",
            progress.phase()
        ))
        .await
    }

    async fn show_ending(
        &self,
        errand: &Errand,
        ending: &Ending,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<Vec<Showing>, ChatError> {
        let to = errand.person();
        let title = errand.goal().title();
        let picks = match ending {
            Ending::Picked(picks) => picks.picks(),
            Ending::Told | Ending::NothingFound | Ending::Unresearched | Ending::Failed => {
                let message = self.send(to, format!("to {to}: {title} ends in {ending:?}")).await?;
                return Ok(vec![Showing::new(message, errand.id(), Vec::new())]);
            }
        };

        let picked = picks.iter().filter_map(|pick| errand.candidate(pick.candidate()));
        let picked = picked.collect::<Vec<_>>();
        let named = picked.iter().map(|candidate| Self::candidate(candidate, photos));
        let named = named.collect::<Vec<_>>().join(", ");
        let message = self.send(to, format!("to {to}: {title} ends in {named}")).await?;

        let shown = picked.iter().map(|candidate| candidate.number()).collect();
        Ok(vec![Showing::new(message, errand.id(), shown)])
    }

    async fn show_news(
        &self,
        errand: &Errand,
        round: &Round,
        picks: &Picks,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<Vec<Showing>, ChatError> {
        let to = errand.person();
        let title = errand.goal().title();
        let news = round.newcomers(picks).into_iter();
        let news = news.filter_map(|pick| errand.candidate(pick.candidate()));
        let news = news.collect::<Vec<_>>();
        let named = news.iter().map(|candidate| Self::candidate(candidate, photos));
        let named = named.collect::<Vec<_>>().join(", ");
        let message = self.send(to, format!("to {to}: {title} has news: {named}")).await?;

        let shown = news.iter().map(|candidate| candidate.number()).collect();
        Ok(vec![Showing::new(message, errand.id(), shown)])
    }

    async fn show_candidates(
        &self,
        to: TelegramId,
        candidates: &[&Candidate],
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<MessageId, ChatError> {
        let shown = candidates.iter().map(|candidate| Self::candidate(candidate, photos));
        let shown = shown.collect::<Vec<_>>().join(", ");

        self.send(to, format!("to {to}: here is {shown}")).await
    }

    async fn show_task_live(
        &self,
        to: TelegramId,
        reply_to: MessageId,
        live: &TaskLive,
    ) -> Result<MessageId, ChatError> {
        self.send(
            to,
            format!(
                "to {to} (reply to {}): task \"{}\", {:?}, {} searches",
                reply_to.number().value(),
                live.task.title(),
                live.task.state(),
                live.searches.len()
            ),
        )
        .await
    }

    async fn redraw_task_live(
        &self,
        message: &shopper_domain::task::TaskLiveMessage,
        live: &TaskLive,
    ) -> Result<(), ChatError> {
        self.act(format!(
            "{} now: task \"{}\", {:?}, {} searches",
            message.message().number().value(),
            live.task.title(),
            live.task.state(),
            live.searches.len()
        ))
        .await
    }

    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError> {
        self.act(format!("{}: {notice}", press.as_str())).await
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.act(format!("left {}", group.value())).await
    }
}

// answers each turn as scripted, keeping what each was given
pub struct FakeAgent {
    said: Mutex<VecDeque<Result<Said, AgentError>>>,
    given: Mutex<Vec<Vec<String>>>,
}

impl FakeAgent {
    pub fn new(said: Vec<Result<Said, AgentError>>) -> Self {
        Self {
            said: Mutex::new(said.into()),
            given: Mutex::new(Vec::new()),
        }
    }

    pub async fn given(&self) -> Vec<Vec<String>> {
        self.given.lock().await.clone()
    }
}

#[async_trait]
impl Agent for FakeAgent {
    async fn take_turn(&self, briefing: &Briefing<'_>) -> Result<Said, AgentError> {
        let name = briefing.person().name();
        let since = format!(
            "answering from message {}",
            briefing.first().number().value()
        );
        let open = briefing.open().iter().map(|errand| {
            let title = errand.goal().title();
            format!("{name} has {title} open")
        });
        let shown = briefing.shown().iter().map(|shown| {
            let message = shown.message().number().value();
            let title = shown.errand().goal().title();
            format!("{message} showed {} of {title}", shown.candidates().len())
        });
        let lines = briefing.lines().iter().map(|line| match line {
            Line::Wrote(message) => format!("{name} wrote: {}", message.text()),
            Line::Answered(answer) => format!("shopper answered: {}", answer.text()),
        });
        let given = open.chain(shown).chain(lines).chain([since]).collect();
        self.given.lock().await.push(given);

        match self.said.lock().await.pop_front() {
            Some(said) => said,
            None => Err(AgentError::new("nothing more is scripted")),
        }
    }
}

#[derive(Default)]
pub struct FakeCursor {
    kept: Mutex<Option<Cursor>>,
}

impl FakeCursor {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl CursorRepository for FakeCursor {
    async fn find(&self) -> Result<Option<Cursor>, StoreError> {
        Ok(self.kept.lock().await.clone())
    }

    async fn put(&self, cursor: &Cursor) -> Result<(), StoreError> {
        *self.kept.lock().await = Some(cursor.clone());

        Ok(())
    }
}

// likes and picks everything it is given, in the order it was found, and keeps a line for each thing it read
#[derive(Default)]
pub struct FakeModels {
    read: Mutex<Vec<String>>,
}

impl FakeModels {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn read(&self) -> Vec<String> {
        self.read.lock().await.clone()
    }

    async fn read_for(&self, doing: &str, case: &Case<'_>) {
        for thing in case.things() {
            let title = thing.candidate().find().title();
            let wants = thing.wants().iter().map(|want| want.name()).collect::<Vec<_>>();
            let wants = wants.join(" or ");
            let line = format!("{doing} {title} for {wants}: {}", thing.text());

            self.read.lock().await.push(line);
        }

        for claim in case.reports().iter().flat_map(|report| report.claims()) {
            self.read.lock().await.push(format!("{doing} knowing: {}", claim.says()));
        }

        for market in case.markets() {
            let lines = market.text().lines().join("; ");
            let line = format!(
                "{doing} pricing {} by: {lines}",
                market.names().join(" or ")
            );

            self.read.lock().await.push(line);
        }
    }
}

#[async_trait]
impl Sifter for FakeModels {
    async fn sift(&self, case: &Case<'_>) -> Result<Vec<Glance>, ModelError> {
        self.read_for("sifted", case).await;
        let glances = case.things().iter().map(|thing| {
            let candidate = thing.candidate().number();
            Glance::new(candidate, Fit::new(10), "It will do")
        });

        Ok(glances.collect())
    }
}

#[async_trait]
impl Comparer for FakeModels {
    async fn compare(&self, case: &Case<'_>) -> Result<Picks, ModelError> {
        self.read_for("compared", case).await;
        let picks = case.things().iter().map(|thing| {
            let candidate = thing.candidate();
            Pick::new(candidate.number(), candidate.find().title(), "It will do")
        });

        Ok(Picks::new("Any of them", picks.collect(), Vec::new()))
    }
}

// an owner who keeps everyone they were asked about
#[derive(Default)]
pub struct FakeOwner {
    asked: Mutex<Vec<Person>>,
}

impl FakeOwner {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn asked(&self) -> Vec<Person> {
        self.asked.lock().await.clone()
    }
}

#[async_trait]
impl Owner for FakeOwner {
    async fn ask_to_let_in(&self, person: &Person) -> Result<(), OwnerError> {
        self.asked.lock().await.push(person.clone());

        Ok(())
    }
}
