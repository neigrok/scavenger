use std::collections::{BTreeMap, VecDeque};

use async_trait::async_trait;
use shopper_domain::answer::{Answer, Delivery};
use shopper_domain::message::{Message, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::request::{LatestChange, Request, RequestId, RequestState};
use shopper_domain::transcript::Line;
use tokio::sync::Mutex;

use crate::agent::{Agent, AgentError, Briefing};
use crate::chat::{Chat, ChatError, GroupId};
use crate::repositories::{
    AnswerRepository, MessageRepository, PutError, RequestRepository, StoreError,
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

// what the bot was made to do, a line each; it refuses its first lines when asked to
#[derive(Default)]
pub struct FakeChat {
    done: Mutex<Vec<String>>,
    refusals: Mutex<usize>,
}

impl FakeChat {
    pub fn new() -> Self {
        Self::refusing(0)
    }

    pub fn refusing(refusals: usize) -> Self {
        Self {
            done: Mutex::new(Vec::new()),
            refusals: Mutex::new(refusals),
        }
    }

    pub async fn done(&self) -> Vec<String> {
        self.done.lock().await.clone()
    }
}

#[async_trait]
impl Chat for FakeChat {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError> {
        let mut refusals = self.refusals.lock().await;
        if *refusals > 0 {
            *refusals -= 1;
            return Err(ChatError::new("say a line", "the chat refused"));
        }

        self.done.lock().await.push(format!("to {to}: {text}"));

        Ok(())
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.done.lock().await.push(format!("left {}", group.value()));

        Ok(())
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

    async fn live(&self, person: TelegramId) -> Result<Vec<Request>, StoreError> {
        let kept = self.kept.lock().await;
        let live = kept
            .iter()
            .filter(|request| request.person() == person && request.state() != RequestState::Ended)
            .cloned()
            .collect();

        Ok(live)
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

        Err(PutError::Outdated(request.id()))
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
        let lines = briefing.lines().iter().map(|line| match line {
            Line::Wrote(message) => format!("{name} wrote: {}", message.text()),
            Line::Answered(answer) => format!("shopper answered: {}", answer.text()),
        });
        let given = requests.chain(lines).chain([since]).collect();
        self.given.lock().await.push(given);

        match self.said.lock().await.pop_front() {
            Some(said) => said,
            None => Err(AgentError::new("the script has no more turns")),
        }
    }
}
