use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use async_trait::async_trait;
use shopper_domain::answer::{Answer, Delivery};
use shopper_domain::message::{Message, MessageNumber};
use shopper_domain::people::{Person, TelegramId};
use shopper_domain::transcript::Line;

use crate::agent::{Agent, AgentError};
use crate::chat::{Chat, ChatError, GroupId};
use crate::repositories::{AnswerRepository, MessageRepository, StoreError};

// keeps a message once by its chat and number, as the store's key does
pub struct FakeMessages {
    kept: Mutex<BTreeMap<(TelegramId, MessageNumber), Message>>,
}

impl FakeMessages {
    pub fn new() -> Self {
        Self {
            kept: Mutex::new(BTreeMap::new()),
        }
    }
}

#[async_trait]
impl MessageRepository for FakeMessages {
    async fn add(&self, message: &Message) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        kept.entry((message.person(), message.number())).or_insert_with(|| message.clone());

        Ok(())
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Message>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let mine = kept.values().filter(|message| message.person() == person).collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }
}

// keeps an answer by its person and the newest message it read, as the store's key does
pub struct FakeAnswers {
    kept: Mutex<BTreeMap<(TelegramId, MessageNumber), Answer>>,
}

impl FakeAnswers {
    pub fn new() -> Self {
        Self {
            kept: Mutex::new(BTreeMap::new()),
        }
    }
}

#[async_trait]
impl AnswerRepository for FakeAnswers {
    async fn add(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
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
        let kept = self.kept.lock().unwrap();
        let mine = kept.values().filter(|answer| answer.person() == person).collect::<Vec<_>>();
        let skipped = mine.len().saturating_sub(most);

        Ok(mine.into_iter().skip(skipped).cloned().collect())
    }

    async fn unsent(&self, person: TelegramId) -> Result<Vec<Answer>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let unsent = kept
            .values()
            .filter(|answer| answer.person() == person && answer.delivery() == Delivery::Unsent)
            .cloned()
            .collect();

        Ok(unsent)
    }

    async fn put(&self, answer: &Answer) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        kept.insert((answer.person(), answer.answering()), answer.clone());

        Ok(())
    }
}

// what the bot was made to do, a line each; it refuses its first lines when asked to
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

    pub fn done(&self) -> Vec<String> {
        self.done.lock().unwrap().clone()
    }
}

#[async_trait]
impl Chat for FakeChat {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError> {
        let mut refusals = self.refusals.lock().unwrap();
        if *refusals > 0 {
            *refusals -= 1;
            return Err(ChatError::new("say a line", "the chat refused"));
        }

        self.done.lock().unwrap().push(format!("to {to}: {text}"));

        Ok(())
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.done.lock().unwrap().push(format!("left {}", group.value()));

        Ok(())
    }
}

// answers each turn as scripted, keeping the lines each was given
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

    pub fn given(&self) -> Vec<Vec<String>> {
        self.given.lock().unwrap().clone()
    }
}

#[async_trait]
impl Agent for FakeAgent {
    async fn take_turn(&self, person: &Person, chat: &[Line<'_>]) -> Result<String, AgentError> {
        let lines = chat
            .iter()
            .map(|line| match line {
                Line::Wrote(message) => format!("{} wrote: {}", person.name(), message.text()),
                Line::Answered(answer) => format!("shopper answered: {}", answer.text()),
            })
            .collect();
        self.given.lock().unwrap().push(lines);

        self.said.lock().unwrap().pop_front().unwrap()
    }
}
