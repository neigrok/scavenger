use crate::buying::advice::Advice;
use crate::task::TaskId;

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
    Advice(Box<Advice>),
}

impl ReportBody {
    pub fn words(&self) -> Option<&str> {
        match self {
            ReportBody::Words(words) => Some(words),
            ReportBody::Advice(_) => None,
        }
    }

    pub fn advice(&self) -> Option<&Advice> {
        match self {
            ReportBody::Words(_) => None,
            ReportBody::Advice(advice) => Some(advice),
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
