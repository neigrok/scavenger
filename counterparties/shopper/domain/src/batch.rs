use crate::answer::Answer;
use crate::entry::Entry;
use crate::listing::Listing;
use crate::market::Market;
use crate::memory::Fact;
use crate::message::Message;
use crate::notice::{NewNotice, Notice};
use crate::people::{Person, TelegramId};
use crate::session::Session;
use crate::task::Task;
use crate::task_report::TaskReport;
use crate::task_search::TaskSearch;
use crate::watch::WatchSchedule;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Market(Market),
    Message(Message),
    NewPerson(Person),
    ChangedPerson(Person),
    NewSession(Session),
    ChangedSession(Session),
    Entry(Entry),
    Answer(Answer),
    Notice(NewNotice),
    TakenNotice(Notice),
    RememberedFact(Fact),
    ForgottenFact { person: TelegramId, text: String },
    NewTask(Task),
    ChangedTask(Task),
    NewSearch(TaskSearch),
    ChangedSearch(TaskSearch),
    NewWatch(WatchSchedule),
    ChangedWatch(WatchSchedule),
    Listing(Listing),
    TaskReport(TaskReport),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    writes: Vec<Write>,
}

impl Batch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn write(&mut self, write: Write) {
        self.writes.push(write);
    }

    pub fn writes(&self) -> &[Write] {
        &self.writes
    }
}
