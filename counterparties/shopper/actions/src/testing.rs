#![allow(clippy::unwrap_used)]
use std::collections::VecDeque;
use std::sync::Mutex;

use async_trait::async_trait;
use counterparty::placing::log::Cursor;
use shopper_domain::answer::{Answer, AnswerId, Reaction};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::advice::Advised;
use shopper_domain::buying::check::Check;
use shopper_domain::buying::kind::{Kind, KindName};
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::seller_answer::SellerAnswer;
use shopper_domain::buying::value::Value;
use shopper_domain::choosing::choice::Choice;
use shopper_domain::choosing::pick::Picked;
use shopper_domain::choosing::sheet::Sheet;
use shopper_domain::entry::{Entry, EntryNumber};
use shopper_domain::listing::{ItemId, Listing, ListingNumber, Mark};
use shopper_domain::memory::Fact;
use shopper_domain::message::{Message, MessageId, MessageNumber};
use shopper_domain::notice::{Notice, NoticeId, NoticeKind};
use shopper_domain::people::{Access, Person, TelegramId};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::session::{Session, SessionId, SessionState};
use shopper_domain::task::{Task, TaskId, TaskLiveMessage, TaskShowing, TaskState};
use shopper_domain::task_report::{ReportBody, ReportNumber, TaskReport};
use shopper_domain::task_search::TaskSearch;
use shopper_domain::watch::{WatchId, WatchSchedule, WatchState};
use time::OffsetDateTime;
use tokio::sync::Mutex as AsyncMutex;

use crate::chat::{Chat, ChatError, GroupId, Photo, PressId, TaskLive};
use crate::choosing::offer_queries::{OfferQueries, QueryError};
use crate::owner::{Owner, OwnerError};
use crate::purchases::PurchaseTables;
use crate::repositories::*;
use crate::tasks::TaskTables;

#[derive(Default)]
struct Kept {
    purchases: Vec<Purchase>,
    choices: Vec<Choice>,
    kinds: Vec<Kind>,
    checks: Vec<Check>,
    seller_answers: Vec<SellerAnswer>,
    people: Vec<Person>,
    sessions: Vec<Session>,
    entries: Vec<Entry>,
    notices: Vec<Notice>,
    messages: Vec<Message>,
    answers: Vec<Answer>,
    facts: Vec<Fact>,
    tasks: Vec<Task>,
    searches: Vec<TaskSearch>,
    listings: Vec<Listing>,
    reports: Vec<TaskReport>,
    task_live_messages: Vec<TaskLiveMessage>,
    settled: Vec<TaskId>,
    task_showings: Vec<TaskShowing>,
    watches: Vec<WatchSchedule>,
    cursor: Option<Cursor>,
    ahead: VecDeque<Batch>,
}

#[derive(Default)]
pub struct FakeErrands {
    kept: Mutex<Kept>,
}

impl FakeErrands {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tables(&self) -> TaskTables<'_> {
        let bought = PurchaseTables::new(self, self, self, self, self);

        TaskTables::new(self, self, self, self, self, bought)
    }

    // another's batch that is kept right before the next one of these
    pub async fn commit_before_next(&self, batch: Batch) {
        self.kept.lock().unwrap().ahead.push_back(batch);
    }

    pub async fn entries(&self) -> Vec<Entry> {
        self.kept.lock().unwrap().entries.clone()
    }

    pub async fn notices(&self) -> Vec<Notice> {
        self.kept.lock().unwrap().notices.clone()
    }

    pub async fn facts(&self) -> Vec<Fact> {
        self.kept.lock().unwrap().facts.clone()
    }

    pub async fn answers(&self) -> Vec<Answer> {
        self.kept.lock().unwrap().answers.clone()
    }

    pub async fn tasks(&self) -> Vec<Task> {
        self.kept.lock().unwrap().tasks.clone()
    }

    pub async fn searches(&self) -> Vec<TaskSearch> {
        self.kept.lock().unwrap().searches.clone()
    }

    pub async fn listings(&self) -> Vec<Listing> {
        self.kept.lock().unwrap().listings.clone()
    }

    pub async fn kinds(&self) -> Vec<Kind> {
        self.kept.lock().unwrap().kinds.clone()
    }

    pub async fn checks(&self) -> Vec<Check> {
        self.kept.lock().unwrap().checks.clone()
    }

    pub async fn reports(&self) -> Vec<TaskReport> {
        self.kept.lock().unwrap().reports.clone()
    }

    pub async fn task_live_messages(&self) -> Vec<TaskLiveMessage> {
        self.kept.lock().unwrap().task_live_messages.clone()
    }

    pub async fn watches(&self) -> Vec<WatchSchedule> {
        self.kept.lock().unwrap().watches.clone()
    }
}

#[async_trait]
impl Batches for FakeErrands {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        let mut kept = self.kept.lock().unwrap();
        if let Some(ahead) = kept.ahead.pop_front() {
            kept.commit(&ahead)?;
        }
        kept.commit(batch)
    }
}

impl Kept {
    fn commit(&mut self, batch: &Batch) -> Result<(), CommitError> {
        for write in batch.writes() {
            match write {
                Write::ChangedPerson(person) => {
                    let kept = self.people.iter().find(|p| p.telegram() == person.telegram());
                    if kept.is_none_or(|k| k.version() + 1 != person.version()) {
                        return Err(CommitError::OutdatedPerson(person.telegram()));
                    }
                }
                Write::ChangedSession(session) => {
                    let kept = self.sessions.iter().find(|s| s.id() == session.id());
                    if kept.is_none_or(|k| k.version() + 1 != session.version()) {
                        return Err(CommitError::OutdatedSession(session.id()));
                    }
                }
                Write::ChangedTask(task) => {
                    let kept = self.tasks.iter().find(|t| t.id() == task.id());
                    if kept.is_none_or(|k| k.version() + 1 != task.version()) {
                        return Err(CommitError::OutdatedTask(task.id()));
                    }
                }
                Write::ChangedSearch(search) => {
                    let kept = self.searches.iter().find(|s| s.order() == search.order());
                    if kept.is_none_or(|k| k.version() + 1 != search.version()) {
                        return Err(CommitError::OutdatedSearch(search.order()));
                    }
                }
                Write::ChangedWatch(watch) => {
                    let kept = self.watches.iter().find(|w| w.id() == watch.id());
                    if kept.is_none_or(|k| k.version() + 1 != watch.version()) {
                        return Err(CommitError::OutdatedWatch(watch.id()));
                    }
                }
                Write::ChangedPurchase(purchase) => {
                    let kept = self.purchases.iter().find(|p| p.task() == purchase.task());
                    if kept.is_none_or(|k| k.version() + 1 != purchase.version()) {
                        return Err(CommitError::OutdatedPurchase(purchase.task()));
                    }
                }
                Write::ChangedChoice(choice) => {
                    let kept = self.choices.iter().find(|c| c.task() == choice.task());
                    if kept.is_none_or(|k| k.version() + 1 != choice.version()) {
                        return Err(CommitError::OutdatedChoice(choice.task()));
                    }
                }
                Write::ChangedKind(kind) => {
                    let kept = self.kinds.iter().find(|k| k.name().key() == kind.name().key());
                    if kept.is_none_or(|k| k.version() + 1 != kind.version()) {
                        return Err(CommitError::OutdatedKind(kind.name().clone()));
                    }
                }
                Write::Message(message) => {
                    if self.messages.iter().any(|kept| kept.id() == message.id()) {
                        return Err(CommitError::KeptMessage(message.id()));
                    }
                }
                Write::NewPerson(_)
                | Write::NewSession(_)
                | Write::Entry(_)
                | Write::Answer(_)
                | Write::Notice(_)
                | Write::TakenNotice(_)
                | Write::RememberedFact(_)
                | Write::ForgottenFact { .. }
                | Write::NewTask(_)
                | Write::NewSearch(_)
                | Write::NewWatch(_)
                | Write::Listing(_)
                | Write::NewPurchase(_)
                | Write::NewChoice(_)
                | Write::NewKind(_)
                | Write::Check(_)
                | Write::SellerAnswer(_)
                | Write::TaskReport(_) => {}
            }
        }
        for write in batch.writes() {
            match write {
                Write::NewPurchase(purchase) => {
                    if self.purchases.iter().all(|p| p.task() != purchase.task()) {
                        self.purchases.push(purchase.clone());
                    }
                }
                Write::ChangedPurchase(purchase) => {
                    self.purchases
                        .iter_mut()
                        .filter(|p| p.task() == purchase.task())
                        .for_each(|p| *p = purchase.clone());
                }
                Write::NewChoice(choice) => {
                    if self.choices.iter().all(|c| c.task() != choice.task()) {
                        self.choices.push(choice.clone());
                    }
                }
                Write::ChangedChoice(choice) => {
                    self.choices
                        .iter_mut()
                        .filter(|c| c.task() == choice.task())
                        .for_each(|c| *c = choice.clone());
                }
                Write::NewKind(kind) => {
                    if self.kinds.iter().all(|k| k.name().key() != kind.name().key()) {
                        self.kinds.push(kind.clone());
                    }
                }
                Write::ChangedKind(kind) => {
                    self.kinds
                        .iter_mut()
                        .filter(|k| k.name().key() == kind.name().key())
                        .for_each(|k| *k = kind.clone());
                }
                Write::Check(check) => {
                    self.checks
                        .retain(|c| !(c.task() == check.task() && c.listing() == check.listing()));
                    self.checks.push(check.clone());
                }
                Write::SellerAnswer(answer) => {
                    self.seller_answers.retain(|a| {
                        !(a.task() == answer.task()
                            && a.listing() == answer.listing()
                            && a.variable() == answer.variable())
                    });
                    self.seller_answers.push(answer.clone());
                }
                Write::NewPerson(person) => {
                    if self.people.iter().all(|p| p.telegram() != person.telegram()) {
                        self.people.push(person.clone());
                    }
                }
                Write::ChangedPerson(person) => {
                    self.people
                        .iter_mut()
                        .filter(|p| p.telegram() == person.telegram())
                        .for_each(|p| *p = person.clone());
                }
                Write::NewSession(session) => {
                    if self.sessions.iter().all(|s| s.id() != session.id()) {
                        self.sessions.push(session.clone());
                    }
                }
                Write::ChangedSession(session) => {
                    self.sessions
                        .iter_mut()
                        .filter(|s| s.id() == session.id())
                        .for_each(|s| *s = session.clone());
                }
                Write::Entry(entry) => self.entries.push(entry.clone()),
                Write::Message(message) => self.messages.push(message.clone()),
                Write::Answer(answer) => {
                    let id = AnswerId::new(self.answers.len() as i64 + 1);
                    self.answers.push(Answer::restored(
                        id,
                        answer.answering(),
                        answer.text(),
                        answer.reaction(),
                        answer.delivery(),
                        answer.showings().to_vec(),
                    ));
                }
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
                        .filter(|n| n.id() == taken.id())
                        .for_each(|n| *n = taken.clone());
                }
                Write::RememberedFact(fact) => {
                    self.facts
                        .retain(|f| !(f.person() == fact.person() && f.text() == fact.text()));
                    self.facts.push(fact.clone());
                }
                Write::ForgottenFact { person, text } => {
                    self.facts.retain(|f| !(f.person() == *person && f.text() == text));
                }
                Write::NewTask(task) => {
                    if self.tasks.iter().all(|t| t.id() != task.id()) {
                        self.tasks.push(task.clone());
                    }
                }
                Write::ChangedTask(task) => {
                    self.tasks
                        .iter_mut()
                        .filter(|t| t.id() == task.id())
                        .for_each(|t| *t = task.clone());
                }
                Write::NewSearch(search) => {
                    if self.searches.iter().all(|s| s.order() != search.order()) {
                        self.searches.push(search.clone());
                    }
                }
                Write::ChangedSearch(search) => {
                    self.searches
                        .iter_mut()
                        .filter(|s| s.order() == search.order())
                        .for_each(|s| *s = search.clone());
                }
                Write::Listing(listing) => {
                    let is_same =
                        |l: &Listing| l.task() == listing.task() && l.item() == listing.item();
                    match self.listings.iter_mut().find(|l| is_same(l)) {
                        Some(kept) => *kept = listing.clone().with_mark(kept.mark()),
                        None => self.listings.push(listing.clone()),
                    }
                }
                Write::TaskReport(report) => {
                    if self
                        .reports
                        .iter()
                        .all(|r| !(r.task() == report.task() && r.number() == report.number()))
                    {
                        self.reports.push(report.clone());
                    }
                }
                Write::NewWatch(watch) => {
                    if self.watches.iter().all(|w| w.id() != watch.id()) {
                        self.watches.push(watch.clone());
                    }
                }
                Write::ChangedWatch(watch) => {
                    self.watches
                        .iter_mut()
                        .filter(|w| w.id() == watch.id())
                        .for_each(|w| *w = watch.clone());
                }
            }
        }
        Ok(())
    }
}

#[async_trait]
impl PersonRepository for FakeErrands {
    async fn find(&self, telegram: TelegramId) -> Result<Option<Person>, StoreError> {
        Ok(self.kept.lock().unwrap().people.iter().find(|p| p.telegram() == telegram).cloned())
    }
    async fn let_in(&self) -> Result<Vec<Person>, StoreError> {
        let mut people: Vec<Person> = self
            .kept
            .lock()
            .unwrap()
            .people
            .iter()
            .filter(|p| p.access() == Access::LetIn)
            .cloned()
            .collect();
        people.sort_by(|a, b| a.name().cmp(b.name()));
        Ok(people)
    }
    async fn waiting(&self) -> Result<Vec<Person>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let waiting = kept.people.iter().filter(|person| person.access() == Access::Asked);
        Ok(waiting.cloned().collect())
    }
}

#[async_trait]
impl SessionRepository for FakeErrands {
    async fn find(&self, id: SessionId) -> Result<Option<Session>, StoreError> {
        Ok(self.kept.lock().unwrap().sessions.iter().find(|s| s.id() == id).cloned())
    }
}

#[async_trait]
impl EntryRepository for FakeErrands {
    async fn chapter(&self, session: SessionId, chapter: u32) -> Result<Vec<Entry>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .entries
            .iter()
            .filter(|e| e.session() == session && e.chapter() == chapter)
            .cloned()
            .collect())
    }
    async fn by_session(&self, session: SessionId) -> Result<Vec<Entry>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .entries
            .iter()
            .filter(|e| e.session() == session)
            .cloned()
            .collect())
    }
    async fn next_number(&self, session: SessionId) -> Result<EntryNumber, StoreError> {
        let kept = self.kept.lock().unwrap();
        let last = kept
            .entries
            .iter()
            .filter(|e| e.session() == session)
            .map(|e| e.number().value())
            .max()
            .unwrap_or(0);
        Ok(EntryNumber::new(last + 1))
    }
}

#[async_trait]
impl NoticeRepository for FakeErrands {
    async fn untaken(&self, session: SessionId) -> Result<Vec<Notice>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .notices
            .iter()
            .filter(|n| n.session() == session && n.turn().is_none())
            .cloned()
            .collect())
    }

    async fn told(&self, session: SessionId) -> Result<Vec<Notice>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let told = kept.notices.iter();

        Ok(told
            .filter(|n| n.session() == session && n.kind() == NoticeKind::Words)
            .cloned()
            .collect())
    }
}

#[async_trait]
impl FactRepository for FakeErrands {
    async fn facts(&self, person: TelegramId) -> Result<Vec<Fact>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .facts
            .iter()
            .filter(|f| f.person() == person)
            .cloned()
            .collect())
    }
}

#[async_trait]
impl MessageRepository for FakeErrands {
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let mine =
            kept.messages.iter().filter(|m| m.id().person() == person).cloned().collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);
        Ok(mine.into_iter().skip(skipped).collect())
    }
}

#[async_trait]
impl AnswerRepository for FakeErrands {
    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let mine = kept
            .answers
            .iter()
            .filter(|a| a.answering().person() == person)
            .cloned()
            .collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);
        Ok(mine.into_iter().skip(skipped).collect())
    }
    async fn undelivered(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .answers
            .iter()
            .filter(|a| a.answering().person() == person && !a.is_delivered())
            .cloned()
            .collect())
    }
    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        kept.answers.iter_mut().filter(|a| a.id() == answer.id()).for_each(|a| *a = answer.clone());
        Ok(())
    }
}

#[async_trait]
impl PurchaseRepository for FakeErrands {
    async fn find(&self, task: TaskId) -> Result<Option<Purchase>, StoreError> {
        Ok(self.kept.lock().unwrap().purchases.iter().find(|p| p.task() == task).cloned())
    }
}

#[async_trait]
impl ChoiceRepository for FakeErrands {
    async fn find(&self, task: TaskId) -> Result<Option<Choice>, StoreError> {
        Ok(self.kept.lock().unwrap().choices.iter().find(|c| c.task() == task).cloned())
    }
}

#[async_trait]
impl KindRepository for FakeErrands {
    async fn find(&self, name: &KindName) -> Result<Option<Kind>, StoreError> {
        let kept = self.kept.lock().unwrap();
        Ok(kept.kinds.iter().find(|k| k.name().key() == name.key()).cloned())
    }
    async fn all(&self) -> Result<Vec<Kind>, StoreError> {
        Ok(self.kept.lock().unwrap().kinds.clone())
    }
}

#[async_trait]
impl CheckRepository for FakeErrands {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Check>, StoreError> {
        let kept = self.kept.lock().unwrap();
        Ok(kept.checks.iter().filter(|c| c.task() == task).cloned().collect())
    }
}

#[async_trait]
impl SellerAnswerRepository for FakeErrands {
    async fn by_task(&self, task: TaskId) -> Result<Vec<SellerAnswer>, StoreError> {
        let kept = self.kept.lock().unwrap();
        Ok(kept.seller_answers.iter().filter(|a| a.task() == task).cloned().collect())
    }
}

#[async_trait]
impl CursorRepository for FakeErrands {
    async fn find(&self) -> Result<Option<Cursor>, StoreError> {
        Ok(self.kept.lock().unwrap().cursor.clone())
    }
    async fn put(&self, cursor: &Cursor) -> Result<(), StoreError> {
        self.kept.lock().unwrap().cursor = Some(cursor.clone());
        Ok(())
    }
}

#[async_trait]
impl TaskRepository for FakeErrands {
    async fn find(&self, id: TaskId) -> Result<Option<Task>, StoreError> {
        Ok(self.kept.lock().unwrap().tasks.iter().find(|t| t.id() == id).cloned())
    }
    async fn open(&self, person: TelegramId) -> Result<Vec<Task>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .tasks
            .iter()
            .filter(|t| {
                t.person() == person
                    && matches!(
                        t.state(),
                        TaskState::Working | TaskState::Waiting | TaskState::Watching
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
        Ok(self
            .kept
            .lock()
            .unwrap()
            .tasks
            .iter()
            .filter(|t| t.person() == person && (include_ended || !t.state().is_ended()))
            .cloned()
            .collect())
    }
    async fn open_count(&self, person: TelegramId) -> Result<usize, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .tasks
            .iter()
            .filter(|t| {
                t.person() == person
                    && matches!(
                        t.state(),
                        TaskState::Working | TaskState::Waiting | TaskState::Watching
                    )
            })
            .count())
    }
    async fn due(&self) -> Result<Vec<Task>, StoreError> {
        let kept = self.kept.lock().unwrap();
        Ok(kept
            .tasks
            .iter()
            .filter(|t| {
                let session = SessionId::task(t.id().uuid());
                let is_woken = kept.notices.iter().any(|n| {
                    n.session() == session && n.wakes_task(t.state()) && n.turn().is_none()
                });
                let is_cut_off = kept
                    .sessions
                    .iter()
                    .any(|s| s.id() == session && s.state() != SessionState::Idle);
                !t.state().is_over() && (is_woken || is_cut_off)
            })
            .cloned()
            .collect())
    }
    async fn open_all(&self) -> Result<Vec<Task>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .tasks
            .iter()
            .filter(|t| {
                matches!(
                    t.state(),
                    TaskState::Working | TaskState::Waiting | TaskState::Watching
                )
            })
            .cloned()
            .collect())
    }
    async fn waking_watch(&self, now: OffsetDateTime) -> Result<Vec<Task>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .tasks
            .iter()
            .filter(|t| {
                t.state() == TaskState::Watching && t.watch_wakes_at().is_some_and(|a| a <= now)
            })
            .cloned()
            .collect())
    }
    async fn ended_watch(&self, now: OffsetDateTime) -> Result<Vec<Task>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .tasks
            .iter()
            .filter(|t| {
                matches!(
                    t.state(),
                    TaskState::Working | TaskState::Waiting | TaskState::Watching
                ) && t.watch_until().is_some_and(|a| a <= now)
            })
            .cloned()
            .collect())
    }
}

#[async_trait]
impl TaskSearchRepository for FakeErrands {
    async fn find(&self, order: OrderId) -> Result<Option<TaskSearch>, StoreError> {
        Ok(self.kept.lock().unwrap().searches.iter().find(|s| s.order() == order).cloned())
    }
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskSearch>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .searches
            .iter()
            .filter(|s| s.task() == task)
            .cloned()
            .collect())
    }
    async fn open(&self) -> Result<Vec<TaskSearch>, StoreError> {
        Ok(self.kept.lock().unwrap().searches.iter().filter(|s| s.is_open()).cloned().collect())
    }
}

#[async_trait]
impl ListingRepository for FakeErrands {
    async fn by_task(&self, task: TaskId) -> Result<Vec<Listing>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .listings
            .iter()
            .filter(|l| l.task() == task)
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
            .unwrap()
            .listings
            .iter()
            .find(|l| l.task() == task && l.number() == number)
            .cloned())
    }
    async fn find_item(&self, task: TaskId, item: ItemId) -> Result<Option<Listing>, StoreError> {
        let kept = self.kept.lock().unwrap();
        Ok(kept.listings.iter().find(|l| l.task() == task && l.item() == item).cloned())
    }
    async fn next_number(&self, task: TaskId) -> Result<ListingNumber, StoreError> {
        let kept = self.kept.lock().unwrap();
        let last = kept
            .listings
            .iter()
            .filter(|l| l.task() == task)
            .map(|l| l.number().value())
            .max()
            .unwrap_or(0);
        Ok(ListingNumber::new(last + 1))
    }
    async fn count_by_order(
        &self,
        order: OrderId,
    ) -> Result<Vec<(CounterpartyId, usize)>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let mut counts: std::collections::BTreeMap<_, usize> = std::collections::BTreeMap::new();
        for l in kept.listings.iter().filter(|l| l.place().order() == order) {
            *counts.entry(l.counterparty().clone()).or_default() += 1;
        }
        Ok(counts.into_iter().collect())
    }
    async fn set_mark(
        &self,
        task: TaskId,
        number: ListingNumber,
        mark: Option<Mark>,
    ) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        if let Some(l) = kept.listings.iter_mut().find(|l| l.task() == task && l.number() == number)
        {
            *l = l.clone().with_mark(mark);
        }
        Ok(())
    }
}

#[async_trait]
impl TaskReportRepository for FakeErrands {
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskReport>, StoreError> {
        Ok(
            self.kept
                .lock()
                .unwrap()
                .reports
                .iter()
                .filter(|r| r.task() == task)
                .cloned()
                .collect(),
        )
    }
    async fn next_number(&self, task: TaskId) -> Result<ReportNumber, StoreError> {
        let kept = self.kept.lock().unwrap();
        let last = kept
            .reports
            .iter()
            .filter(|r| r.task() == task)
            .map(|r| r.number().value())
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
            .unwrap()
            .task_live_messages
            .iter()
            .find(|l| l.message() == message)
            .copied())
    }
    async fn by_task(&self, task: TaskId) -> Result<Option<TaskLiveMessage>, StoreError> {
        Ok(self.kept.lock().unwrap().task_live_messages.iter().find(|l| l.task() == task).copied())
    }
    async fn put(&self, live: &TaskLiveMessage) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        match kept.task_live_messages.iter().position(|l| l.task() == live.task()) {
            Some(at) => kept.task_live_messages[at] = *live,
            None => kept.task_live_messages.push(*live),
        }
        kept.settled.retain(|task| *task != live.task());
        Ok(())
    }
    async fn unsettled(&self) -> Result<Vec<TaskLiveMessage>, StoreError> {
        let kept = self.kept.lock().unwrap();
        Ok(kept
            .task_live_messages
            .iter()
            .filter(|l| !kept.settled.contains(&l.task()))
            .copied()
            .collect())
    }
    async fn settle(&self, task: TaskId) -> Result<(), StoreError> {
        self.kept.lock().unwrap().settled.push(task);
        Ok(())
    }
}

#[async_trait]
impl WatchScheduleRepository for FakeErrands {
    async fn find(&self, id: WatchId) -> Result<Option<WatchSchedule>, StoreError> {
        Ok(self.kept.lock().unwrap().watches.iter().find(|w| w.id() == id).cloned())
    }
    async fn by_task(&self, task: TaskId) -> Result<Vec<WatchSchedule>, StoreError> {
        Ok(
            self.kept
                .lock()
                .unwrap()
                .watches
                .iter()
                .filter(|w| w.task() == task)
                .cloned()
                .collect(),
        )
    }
    async fn unsettled(&self) -> Result<Vec<WatchSchedule>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .watches
            .iter()
            .filter(|w| matches!(w.state(), WatchState::Pending | WatchState::Ending))
            .cloned()
            .collect())
    }
    async fn running(&self) -> Result<Vec<WatchSchedule>, StoreError> {
        Ok(self
            .kept
            .lock()
            .unwrap()
            .watches
            .iter()
            .filter(|w| w.state() == WatchState::Running)
            .cloned()
            .collect())
    }
}

#[async_trait]
impl TaskShowingRepository for FakeErrands {
    async fn put(&self, showing: &TaskShowing) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        match kept.task_showings.iter().position(|s| s.message() == showing.message()) {
            Some(at) => kept.task_showings[at] = showing.clone(),
            None => kept.task_showings.push(showing.clone()),
        }
        Ok(())
    }
    async fn find(&self, message: MessageId) -> Result<Option<TaskShowing>, StoreError> {
        Ok(
            self.kept
                .lock()
                .unwrap()
                .task_showings
                .iter()
                .find(|s| s.message() == message)
                .cloned(),
        )
    }
}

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
        self.failures.lock().unwrap().push_back(failure);
    }
    pub async fn done(&self) -> Vec<String> {
        self.done.lock().unwrap().clone()
    }
    async fn act(&self, act: String) -> Result<(), ChatError> {
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            return Err(failure);
        }
        self.done.lock().unwrap().push(act);
        Ok(())
    }
    async fn send(&self, to: TelegramId, sent: String) -> Result<MessageId, ChatError> {
        self.act(sent).await?;
        let mut sent = self.sent.lock().unwrap();
        *sent += 1;
        Ok(MessageId::new(
            self.bot(),
            to,
            MessageNumber::new(500 + *sent),
        ))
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
    async fn reply(
        &self,
        to: TelegramId,
        text: &str,
        reply_to: MessageId,
    ) -> Result<MessageId, ChatError> {
        self.send(
            to,
            format!("to {to} (reply to {}): {text}", reply_to.number().value()),
        )
        .await
    }
    async fn react(&self, message: MessageId, reaction: Reaction) -> Result<(), ChatError> {
        self.act(format!(
            "{} on {} of {}",
            reaction.emoji(),
            message.number().value(),
            message.person()
        ))
        .await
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
        message: &TaskLiveMessage,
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
    async fn show_advised(
        &self,
        task: &Task,
        body: &ReportBody,
        listing: &Listing,
        photo: Option<&Photo>,
    ) -> Result<TaskShowing, ChatError> {
        let number = listing.number();
        let advised = body.advice().and_then(|advice| advice.offer(number)).map(Advised::name);
        let picked = body.pick().and_then(|pick| pick.offer(number)).map(Picked::name);
        let named = advised.or(picked).unwrap_or("not advised");
        let photo = photo.map_or("no photo", Photo::name);
        let said = format!("to {}: advised {named} ({photo})", task.person());
        let message = self.send(task.person(), said).await?;
        Ok(TaskShowing::new(task.id(), message, vec![listing.number()]))
    }
    async fn show_task_listing(
        &self,
        task: &Task,
        listing: &Listing,
        photo: Option<&Photo>,
    ) -> Result<TaskShowing, ChatError> {
        let photo = photo.map_or("no photo", Photo::name);
        let said = format!(
            "to {}: listing {} ({photo})",
            task.person(),
            listing.title()
        );
        let message = self.send(task.person(), said).await?;
        Ok(TaskShowing::new(task.id(), message, vec![listing.number()]))
    }
    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError> {
        self.act(format!("{}: {notice}", press.as_str())).await
    }
    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.act(format!("left {}", group.value())).await
    }
}

#[derive(Default)]
pub struct FakeOwner {
    asked: AsyncMutex<Vec<Person>>,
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

// finds the same offers whatever it is asked
pub struct FakeOfferQueries {
    found: Vec<u32>,
}

impl FakeOfferQueries {
    pub fn finding(found: &[u32]) -> Self {
        Self {
            found: found.to_vec(),
        }
    }
}

#[async_trait]
impl OfferQueries for FakeOfferQueries {
    async fn ask(&self, _: &Sheet, _: &str) -> Result<Sheet, QueryError> {
        let rows = self.found.iter().map(|number| vec![Some(Value::number(f64::from(*number)))]);

        Ok(Sheet::new(vec!["number".to_owned()], rows.collect()))
    }
}
