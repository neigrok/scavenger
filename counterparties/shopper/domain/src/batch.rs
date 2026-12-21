use crate::answer::Answer;
use crate::candidate::Candidate;
use crate::entry::Entry;
use crate::errand::{Errand, ErrandId};
use crate::listing::Listing;
use crate::market::Market;
use crate::memory::Fact;
use crate::notice::{NewNotice, Notice};
use crate::people::{Person, TelegramId};
use crate::session::Session;
use crate::showing::Showing;
use crate::step::Step;
use crate::task::Task;
use crate::task_report::TaskReport;
use crate::task_search::TaskSearch;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    NewErrand(Errand),
    // kept only over the version before it
    ChangedErrand(Errand),
    Candidate {
        errand: ErrandId,
        candidate: Candidate,
    },
    // a need worked out twice is one step: a step known by its id is left as it is
    NeededStep(Step),
    // kept only over the version before it
    ChangedStep(Step),
    // one its errand no longer needed when its turn came; gone, so it is a step again once it is needed again
    UnneededStep(Step),
    Showing(Showing),
    // kept over an older one of its segment from its counterparty
    Market(Market),
    // someone who wrote for the first time: known before, they are left as they were
    NewPerson(Person),
    // kept only over the version before it
    ChangedPerson(Person),
    // a chat or a task's session, kept only over the version before it
    NewSession(Session),
    ChangedSession(Session),
    // a step of a turn, appended once by its number
    Entry(Entry),
    Answer(Answer),
    Notice(NewNotice),
    TakenNotice(Notice),
    RememberedFact(Fact),
    ForgottenFact {
        person: TelegramId,
        text: String,
    },
    NewTask(Task),
    ChangedTask(Task),
    NewSearch(TaskSearch),
    ChangedSearch(TaskSearch),
    Listing(Listing),
    TaskReport(TaskReport),
}

// what is kept together or not at all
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

// an errand after something happened to it, with what there is to keep of that
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    errand: Errand,
    batch: Batch,
}

impl Outcome {
    pub fn new(errand: Errand, batch: Batch) -> Self {
        Self { errand, batch }
    }

    pub fn errand(&self) -> &Errand {
        &self.errand
    }

    pub fn batch(&self) -> &Batch {
        &self.batch
    }

    pub fn into_parts(self) -> (Errand, Batch) {
        (self.errand, self.batch)
    }
}
