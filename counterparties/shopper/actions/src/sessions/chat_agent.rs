use async_trait::async_trait;
use llm::conversation::Journal;
use shopper_domain::entry::Entry;
use shopper_domain::memory::Fact;
use shopper_domain::message::MessageId;
use shopper_domain::people::Person;
use shopper_domain::session::Session;
use time::OffsetDateTime;

use crate::agent::{AgentError, Said};

#[derive(Debug, thiserror::Error)]
pub enum TurnFailure {
    #[error("{0}")]
    Model(#[from] AgentError),
    #[error("a step of the turn can't be kept: {0}")]
    Journal(String),
}

pub struct ChatTurn<'a> {
    person: &'a Person,
    session: &'a Session,
    entries: &'a [Entry],
    now: OffsetDateTime,
    asked: MessageId,
}

impl<'a> ChatTurn<'a> {
    pub fn new(
        person: &'a Person,
        session: &'a Session,
        entries: &'a [Entry],
        now: OffsetDateTime,
        asked: MessageId,
    ) -> Self {
        Self {
            person,
            session,
            entries,
            now,
            asked,
        }
    }

    pub fn person(&self) -> &'a Person {
        self.person
    }

    pub fn session(&self) -> &'a Session {
        self.session
    }

    pub fn entries(&self) -> &'a [Entry] {
        self.entries
    }

    pub fn now(&self) -> OffsetDateTime {
        self.now
    }

    pub fn asked(&self) -> MessageId {
        self.asked
    }
}

#[async_trait]
pub trait ChatAgent: Send + Sync {
    fn edition(&self) -> &str;

    fn recap(&self, person: &Person, facts: &[Fact], entries: &[Entry]) -> String;

    async fn answer(&self, turn: &ChatTurn<'_>, journal: &dyn Journal)
    -> Result<Said, TurnFailure>;
}
