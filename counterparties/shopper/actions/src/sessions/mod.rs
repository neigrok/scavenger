pub mod chapter;
pub mod chat_agent;
pub mod journal;
pub mod release_sessions;
pub mod take_turn;

use crate::repositories::{EntryRepository, FactRepository, NoticeRepository, SessionRepository};

// the tables a chat session keeps: its transcript, what wakes it, and what the chat agent noted of its person
#[derive(Clone, Copy)]
pub struct SessionTables<'a> {
    pub(crate) sessions: &'a dyn SessionRepository,
    pub(crate) entries: &'a dyn EntryRepository,
    pub(crate) notices: &'a dyn NoticeRepository,
    pub(crate) facts: &'a dyn FactRepository,
}

impl<'a> SessionTables<'a> {
    pub fn new(
        sessions: &'a dyn SessionRepository,
        entries: &'a dyn EntryRepository,
        notices: &'a dyn NoticeRepository,
        facts: &'a dyn FactRepository,
    ) -> Self {
        Self {
            sessions,
            entries,
            notices,
            facts,
        }
    }
}
