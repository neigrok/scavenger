use crate::task::TaskId;
use crate::task_picks::ListingPicks;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReportNumber(u32);

impl ReportNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportBody {
    Words(String),
    Picks(ListingPicks),
}

impl ReportBody {
    pub fn words(&self) -> Option<&str> {
        match self {
            ReportBody::Words(words) => Some(words),
            ReportBody::Picks(_) => None,
        }
    }

    pub fn picks(&self) -> Option<&ListingPicks> {
        match self {
            ReportBody::Words(_) => None,
            ReportBody::Picks(picks) => Some(picks),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskReport {
    task: TaskId,
    number: ReportNumber,
    body: ReportBody,
}

impl TaskReport {
    pub fn new(task: TaskId, number: ReportNumber, body: ReportBody) -> Self {
        Self { task, number, body }
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn number(&self) -> ReportNumber {
        self.number
    }

    pub fn body(&self) -> &ReportBody {
        &self.body
    }
}
