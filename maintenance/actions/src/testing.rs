use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use maintenance_domain::batch::{Batch, Write};
use maintenance_domain::command::Command;
use maintenance_domain::ids::{ChatMessage, ClientId, PressToken, QuestionId, SaidId};
use maintenance_domain::question::{Form, Question, QuestionState};
use maintenance_domain::said::Said;

use crate::chat::{ChatError, OperatorChat};
use crate::repositories::{
    Batches, CommandRepository, CommitError, Page, QuestionRepository, SaidRepository, StoreError,
};

#[derive(Clone, Default)]
struct Kept {
    questions: BTreeMap<QuestionId, Question>,
    said: Vec<Said>,
    commands: Vec<Command>,
}

// every table in memory, a batch kept whole or not at all
#[derive(Default)]
pub struct MemoryStore {
    kept: Mutex<Kept>,
}

impl MemoryStore {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl QuestionRepository for MemoryStore {
    async fn find(&self, id: QuestionId) -> Result<Option<Question>, StoreError> {
        Ok(self.kept().questions.get(&id).cloned())
    }

    async fn shown_as(&self, message: ChatMessage) -> Result<Option<Question>, StoreError> {
        let kept = self.kept();

        Ok(kept.questions.values().find(|question| question.shown() == Some(message)).cloned())
    }

    async fn open_for_words(&self) -> Result<Vec<Question>, StoreError> {
        let kept = self.kept();
        let open = kept.questions.values().filter(|question| {
            question.state() == QuestionState::Open
                && matches!(question.form(), Form::Written { .. })
        });

        Ok(open.cloned().collect())
    }
}

#[async_trait]
impl SaidRepository for MemoryStore {
    async fn waiting(&self, client: &ClientId, page: Page) -> Result<Vec<Said>, StoreError> {
        let kept = self.kept();
        let to_client = kept.said.iter().filter(|said| said.to() == client);
        let paged = to_client.skip(page.offset() as usize).take(page.limit() as usize);

        Ok(paged.cloned().collect())
    }

    async fn find(&self, id: SaidId) -> Result<Option<Said>, StoreError> {
        Ok(self.kept().said.iter().find(|said| said.id() == id).cloned())
    }

    async fn forget(&self, client: &ClientId, id: SaidId) -> Result<(), StoreError> {
        self.kept().said.retain(|said| !(said.to() == client && said.id() == id));

        Ok(())
    }
}

#[async_trait]
impl CommandRepository for MemoryStore {
    async fn all(&self) -> Result<Vec<Command>, StoreError> {
        Ok(self.kept().commands.clone())
    }

    async fn put(&self, client: &ClientId, commands: &[Command]) -> Result<(), StoreError> {
        let mut kept = self.kept();
        kept.commands.retain(|command| command.client() != client);
        kept.commands.extend_from_slice(commands);

        Ok(())
    }
}

#[async_trait]
impl Batches for MemoryStore {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        let mut kept = self.kept();
        let mut changed = kept.clone();

        for write in batch.writes() {
            match write {
                Write::NewQuestion(question) => {
                    changed.questions.entry(question.id()).or_insert_with(|| question.clone());
                }
                Write::ChangedQuestion(question) => {
                    let before = changed.questions.get(&question.id()).map(Question::version);
                    if before != Some(question.version() - 1) {
                        return Err(CommitError::OutdatedQuestion(question.id()));
                    }
                    changed.questions.insert(question.id(), question.clone());
                }
                Write::Said(said) => {
                    if !changed.said.iter().any(|kept| kept.id() == said.id()) {
                        changed.said.push(said.clone());
                    }
                }
            }
        }

        *kept = changed;

        Ok(())
    }
}

// a chat that keeps everything it was asked to do, and numbers what it shows from 1000
#[derive(Default)]
pub struct FakeChat {
    pub told: Mutex<Vec<String>>,
    pub codes: Mutex<Vec<(String, String)>>,
    pub shown: Mutex<Vec<String>>,
    pub settled: Mutex<Vec<(String, Option<String>)>>,
    pub wiped: Mutex<Vec<ChatMessage>>,
    pub acknowledged: Mutex<Vec<(String, Option<String>)>>,
}

#[async_trait]
impl OperatorChat for FakeChat {
    async fn tell(&self, text: &str) -> Result<(), ChatError> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner).push(text.to_owned());

        Ok(())
    }

    async fn show_code(&self, link: &str, caption: &str) -> Result<(), ChatError> {
        let mut codes = self.codes.lock().unwrap_or_else(PoisonError::into_inner);
        codes.push((link.to_owned(), caption.to_owned()));

        Ok(())
    }

    async fn show(&self, question: &Question) -> Result<ChatMessage, ChatError> {
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        shown.push(question.text().to_owned());

        Ok(ChatMessage::new(1000 + shown.len() as i64))
    }

    async fn settle(&self, question: &Question, answer: Option<&str>) -> Result<(), ChatError> {
        let mut settled = self.settled.lock().unwrap_or_else(PoisonError::into_inner);
        settled.push((question.text().to_owned(), answer.map(str::to_owned)));

        Ok(())
    }

    async fn wipe(&self, message: ChatMessage) -> Result<(), ChatError> {
        self.wiped.lock().unwrap_or_else(PoisonError::into_inner).push(message);

        Ok(())
    }

    async fn acknowledge(&self, press: &PressToken, notice: Option<&str>) -> Result<(), ChatError> {
        let mut acknowledged = self.acknowledged.lock().unwrap_or_else(PoisonError::into_inner);
        acknowledged.push((press.as_str().to_owned(), notice.map(str::to_owned)));

        Ok(())
    }
}
