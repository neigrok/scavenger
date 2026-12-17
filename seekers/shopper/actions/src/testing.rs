use std::collections::{BTreeMap, VecDeque};

use async_trait::async_trait;
use seeker::log::Cursor;
use shopper_domain::answer::{Answer, Delivery};
use shopper_domain::card::{Card, CardFace};
use shopper_domain::judgment::{Judgment, Judgments, Mark, Opinion, Reading, Showing};
use shopper_domain::message::{Message, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::request::{LatestChange, Request, RequestId, RequestState};
use shopper_domain::sighting::ItemId;
use shopper_domain::transcript::Line;
use tokio::sync::Mutex;

use crate::agent::{Agent, AgentError, Briefing};
use crate::chat::{Chat, ChatError, GroupId, Photo, PressId};
use crate::judge::{Case, Judge, JudgeError};
use crate::repositories::{
    AnswerRepository, CardRepository, CursorRepository, JudgmentRepository, MessageRepository,
    PutError, RequestRepository, StoreError,
};

// keeps a message once by its chat and number, as the store's key does
#[derive(Default)]
pub struct FakeMessages {
    kept: Mutex<BTreeMap<(TelegramId, MessageNumber), Message>>,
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
        kept.entry((message.person(), message.number())).or_insert_with(|| message.clone());

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.values().filter(|message| message.person() == person).collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }
}

// keeps an answer by its person and the newest message it read, as the store's key does
#[derive(Default)]
pub struct FakeAnswers {
    kept: Mutex<BTreeMap<(TelegramId, MessageNumber), Answer>>,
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
        let key = (answer.person(), answer.answering());
        if kept.contains_key(&key) {
            return Err(StoreError::new(
                "keep an answer",
                &format!("message {} is answered already", key.1.value()),
            ));
        }

        kept.insert(key, answer.clone());

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.values().filter(|answer| answer.person() == person).collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }

    async fn unsent(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().await;
        let unsent = kept
            .values()
            .filter(|answer| answer.person() == person && answer.delivery() == Delivery::Unsent)
            .cloned()
            .collect();

        Ok(unsent)
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().await;
        kept.insert((answer.person(), answer.answering()), answer.clone());

        Ok(())
    }
}

// what the bot was made to do, a line each; its cards are numbered from 501, and what it is told to fail at first
// fails in turn
#[derive(Default)]
pub struct FakeChat {
    done: Mutex<Vec<String>>,
    shown: Mutex<i64>,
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
}

#[async_trait]
impl Chat for FakeChat {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError> {
        self.act(format!("to {to}: {text}")).await
    }

    async fn show(
        &self,
        to: TelegramId,
        face: &CardFace,
        photo: Option<&Photo>,
    ) -> Result<MessageNumber, ChatError> {
        let photo = photo.map_or("no photo", Photo::name);
        let change = face.change().map(|change| format!("{change} / ")).unwrap_or_default();
        let title = face.title();
        let reason = face.reason();
        self.act(format!(
            "card to {to}: {change}{title} / {reason} / {photo}"
        ))
        .await?;

        let mut shown = self.shown.lock().await;
        *shown += 1;

        Ok(MessageNumber::new(500 + *shown))
    }

    async fn mark(&self, card: &Card, mark: Mark) -> Result<(), ChatError> {
        self.act(format!("card {} is {mark:?}", card.number().value())).await
    }

    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError> {
        self.act(format!("{}: {notice}", press.as_str())).await
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.act(format!("left {}", group.value())).await
    }
}

// what someone else does to a request between its being read and put
enum BeforeNextPut {
    Taken,
    Moved,
}

// keeps a request once under its id, and replaces it only with a change to the version it keeps
#[derive(Default)]
pub struct FakeRequests {
    kept: Mutex<Vec<Request>>,
    before_next_put: Mutex<Option<BeforeNextPut>>,
}

impl FakeRequests {
    pub fn new() -> Self {
        Self::default()
    }

    // the send loop puts the request as taken just before the next put, which is then outdated
    pub async fn take_before_next_put(&self) {
        *self.before_next_put.lock().await = Some(BeforeNextPut::Taken);
    }

    // its person's change is put just before the next put, which is then outdated
    pub async fn move_before_next_put(&self) {
        *self.before_next_put.lock().await = Some(BeforeNextPut::Moved);
    }
}

#[async_trait]
impl RequestRepository for FakeRequests {
    async fn add(&self, request: &Request) -> Result<Request, StoreError> {
        let mut kept = self.kept.lock().await;

        if let Some(before) = kept.iter().find(|before| before.id() == request.id()) {
            return Ok(before.clone());
        }
        kept.push(request.clone());

        Ok(request.clone())
    }

    async fn find(&self, person: TelegramId, id: RequestId) -> Result<Option<Request>, StoreError> {
        let kept = self.kept.lock().await;
        let found = kept.iter().find(|request| request.person() == person && request.id() == id);

        Ok(found.cloned())
    }

    async fn by_id(&self, id: RequestId) -> Result<Option<Request>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept.iter().find(|request| request.id() == id).cloned())
    }

    async fn all_live(&self) -> Result<Vec<Request>, StoreError> {
        let kept = self.kept.lock().await;
        let live = kept.iter().filter(|request| request.state() != RequestState::Ended);

        Ok(live.cloned().collect())
    }

    async fn searching(&self) -> Result<Vec<Request>, StoreError> {
        let kept = self.kept.lock().await;
        let searching = kept.iter().filter(|request| request.state() == RequestState::Searching);

        Ok(searching.cloned().collect())
    }

    async fn live(&self, person: TelegramId) -> Result<Vec<Request>, StoreError> {
        let live = self.all_live().await?;

        Ok(live.into_iter().filter(|request| request.person() == person).collect())
    }

    async fn owed(&self) -> Result<Vec<Request>, StoreError> {
        let kept = self.kept.lock().await;

        Ok(kept
            .iter()
            .filter(|request| request.latest_change() == LatestChange::Owed)
            .cloned()
            .collect())
    }

    async fn put(&self, request: &Request) -> Result<(), PutError> {
        let meanwhile = self.before_next_put.lock().await.take();
        let mut kept = self.kept.lock().await;

        for before in kept.iter_mut().filter(|before| before.id() == request.id()) {
            let version = before.version() + 1;
            match meanwhile {
                Some(BeforeNextPut::Taken) => {
                    *before = before.clone().taken().with_version(version)
                }
                Some(BeforeNextPut::Moved) => *before = before.clone().with_version(version),
                None => {}
            }

            if before.version() == request.version() {
                *before = request.clone().with_version(request.version() + 1);
                return Ok(());
            }
        }

        Err(PutError::Outdated(format!("request {}", request.id())))
    }
}

// answers each turn as scripted, keeping what each was given
pub struct FakeAgent {
    said: Mutex<VecDeque<Result<String, AgentError>>>,
    given: Mutex<Vec<Vec<String>>>,
}

impl FakeAgent {
    pub fn new(said: Vec<Result<String, AgentError>>) -> Self {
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
    async fn take_turn(&self, briefing: &Briefing<'_>) -> Result<String, AgentError> {
        let name = briefing.person().name();
        let since = format!("answering from message {}", briefing.first().value());
        let requests = briefing
            .requests()
            .iter()
            .map(|request| format!("{name} has {}", request.terms().json()));
        let cards = briefing.cards().iter().map(|card| {
            let mark = briefing.judgments().mark(card);
            format!("{name} was shown {}, marked {mark:?}", card.face().title())
        });
        let lines = briefing.lines().iter().map(|line| match line {
            Line::Wrote(message) => format!("{name} wrote: {}", message.text()),
            Line::Answered(answer) => format!("shopper answered: {}", answer.text()),
        });
        let given = requests.chain(cards).chain(lines).chain([since]).collect();
        self.given.lock().await.push(given);

        match self.said.lock().await.pop_front() {
            Some(said) => said,
            None => Err(AgentError::new("the script has no more turns")),
        }
    }
}

// keeps a judgment once by its request and item, and replaces it only with a change to the version it keeps
#[derive(Default)]
pub struct FakeJudgments {
    kept: Mutex<Vec<Judgment>>,
    before_next_put: Mutex<Option<Judgment>>,
}

impl FakeJudgments {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn all(&self) -> Vec<Judgment> {
        self.kept.lock().await.clone()
    }

    // someone else puts this one just before the next put, which is then outdated
    pub async fn put_before_next(&self, judgment: Judgment) {
        *self.before_next_put.lock().await = Some(judgment);
    }
}

#[async_trait]
impl JudgmentRepository for FakeJudgments {
    async fn add(&self, judgment: &Judgment) -> Result<(), StoreError> {
        self.kept.lock().await.push(judgment.clone());

        Ok(())
    }

    async fn find(&self, request: RequestId, item: ItemId) -> Result<Option<Judgment>, StoreError> {
        let kept = self.kept.lock().await;
        let found =
            kept.iter().find(|judgment| judgment.request() == request && judgment.item() == item);

        Ok(found.cloned())
    }

    async fn on_requests(&self, requests: &[RequestId]) -> Result<Judgments, StoreError> {
        let kept = self.kept.lock().await;
        let asked_for = kept.iter().filter(|judgment| requests.contains(&judgment.request()));

        Ok(Judgments::new(asked_for.cloned().collect()))
    }

    async fn next_to_judge(&self, requests: &[RequestId]) -> Result<Option<Judgment>, StoreError> {
        let kept = self.kept.lock().await;
        let waiting = kept
            .iter()
            .filter(|judgment| requests.contains(&judgment.request()))
            .filter(|judgment| judgment.reading() == Reading::Waiting);

        Ok(waiting.min_by_key(|judgment| judgment.sighting().seen_at()).cloned())
    }

    async fn next_to_show(&self, requests: &[RequestId]) -> Result<Option<Judgment>, StoreError> {
        let kept = self.kept.lock().await;
        let due = kept
            .iter()
            .filter(|judgment| requests.contains(&judgment.request()))
            .filter(|judgment| matches!(judgment.showing(), Showing::Due | Showing::DueAgain));

        Ok(due.min_by_key(|judgment| judgment.sighting().seen_at()).cloned())
    }

    async fn put(&self, judgment: &Judgment) -> Result<(), PutError> {
        let mut kept = self.kept.lock().await;

        for put in [
            self.before_next_put.lock().await.take().as_ref(),
            Some(judgment),
        ] {
            let Some(put) = put else {
                continue;
            };

            let before = kept.iter_mut().find(|before| {
                before.request() == put.request()
                    && before.item() == put.item()
                    && before.version() == put.version()
            });
            let Some(before) = before else {
                return Err(PutError::Outdated(format!(
                    "the judgment of {}",
                    put.item()
                )));
            };
            *before = put.clone().with_version(put.version() + 1);
        }

        Ok(())
    }
}

// keeps a card by its chat and number, as the store's key does
#[derive(Default)]
pub struct FakeCards {
    kept: Mutex<BTreeMap<(TelegramId, MessageNumber), Card>>,
}

impl FakeCards {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl CardRepository for FakeCards {
    async fn add(&self, card: &Card) -> Result<(), StoreError> {
        self.kept.lock().await.insert((card.person(), card.number()), card.clone());

        Ok(())
    }

    async fn find(
        &self,
        person: TelegramId,
        number: MessageNumber,
    ) -> Result<Option<Card>, StoreError> {
        Ok(self.kept.lock().await.get(&(person, number)).cloned())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Card>, StoreError> {
        let kept = self.kept.lock().await;
        let mine = kept.values().filter(|card| card.person() == person).collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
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

// judges each item as scripted, keeping what it was given of each
pub struct FakeJudge {
    opinions: Mutex<VecDeque<Result<Opinion, JudgeError>>>,
    given: Mutex<Vec<String>>,
}

impl FakeJudge {
    pub fn new(opinions: Vec<Result<Opinion, JudgeError>>) -> Self {
        Self {
            opinions: Mutex::new(opinions.into()),
            given: Mutex::new(Vec::new()),
        }
    }

    pub async fn given(&self) -> Vec<String> {
        self.given.lock().await.clone()
    }
}

#[async_trait]
impl Judge for FakeJudge {
    async fn judge(&self, case: &Case<'_>) -> Result<Opinion, JudgeError> {
        let titles = |judgments: &[&Judgment]| {
            judgments
                .iter()
                .map(|judgment| judgment.sighting().title().to_owned())
                .collect::<Vec<_>>()
        };
        self.given.lock().await.push(format!(
            "{} reads {:?}, before {:?}; fitting {:?}, pressed {:?}",
            case.title(),
            case.text(),
            case.earlier(),
            titles(case.fitting()),
            titles(case.examples())
        ));

        match self.opinions.lock().await.pop_front() {
            Some(opinion) => opinion,
            None => Err(JudgeError::Unavailable {
                reason: "the script has no more opinions".to_owned(),
            }),
        }
    }
}
