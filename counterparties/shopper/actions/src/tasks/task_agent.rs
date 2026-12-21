use async_trait::async_trait;
use llm::conversation::Journal;
use shopper_domain::entry::Entry;
use shopper_domain::people::Person;
use shopper_domain::session::Session;
use shopper_domain::task::Task;
use shopper_domain::task_report::TaskReport;
use shopper_domain::task_search::TaskSearch;
use time::OffsetDateTime;

use crate::agent::{AgentError, Said};

#[derive(Debug, thiserror::Error)]
pub enum TurnFailure {
    #[error("{0}")]
    Model(#[from] AgentError),
    #[error("a step of the turn can't be kept: {0}")]
    Journal(String),
}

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

    fn recap(
        &self,
        person: &Person,
        task: &Task,
        searches: &[TaskSearch],
        reports: &[TaskReport],
        entries: &[Entry],
    ) -> String;

    async fn answer(&self, turn: &TaskTurn<'_>, journal: &dyn Journal)
    -> Result<Said, TurnFailure>;
}
