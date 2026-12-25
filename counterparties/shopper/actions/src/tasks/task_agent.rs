use async_trait::async_trait;
use llm::conversation::Journal;
use shopper_domain::entry::Entry;
use shopper_domain::people::Person;
use shopper_domain::session::Session;
use shopper_domain::task::Task;
use time::OffsetDateTime;

use crate::agent::{Said, TurnFailure};
use crate::tasks::read_task::TaskReading;

pub struct TaskTurn<'a> {
    task: &'a Task,
    session: &'a Session,
    entries: &'a [Entry],
    now: OffsetDateTime,
}

impl<'a> TaskTurn<'a> {
    pub fn new(
        task: &'a Task,
        session: &'a Session,
        entries: &'a [Entry],
        now: OffsetDateTime,
    ) -> Self {
        Self {
            task,
            session,
            entries,
            now,
        }
    }

    pub fn task(&self) -> &'a Task {
        self.task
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
}

#[async_trait]
pub trait TaskAgent: Send + Sync {
    fn edition(&self) -> &str;

    // the first message of a new chapter, written from what is kept
    fn recap(&self, person: &Person, reading: &TaskReading, entries: &[Entry]) -> String;

    async fn answer(&self, turn: &TaskTurn<'_>, journal: &dyn Journal)
    -> Result<Said, TurnFailure>;
}

// who chooses what a purchase comes to: a ranking, by criteria its agent writes, or its agent by its own judgement
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buyer {
    Ranking,
    Choosing,
}

// the agents that work tasks. What only finds something out goes to the one whose purchases are ranked
#[derive(Clone, Copy)]
pub struct TaskAgents<'a> {
    ranking: &'a dyn TaskAgent,
    choosing: &'a dyn TaskAgent,
}

impl<'a> TaskAgents<'a> {
    pub fn new(ranking: &'a dyn TaskAgent, choosing: &'a dyn TaskAgent) -> Self {
        Self { ranking, choosing }
    }

    pub fn working_for(&self, buyer: Option<Buyer>) -> &'a dyn TaskAgent {
        match buyer {
            None | Some(Buyer::Ranking) => self.ranking,
            Some(Buyer::Choosing) => self.choosing,
        }
    }
}
