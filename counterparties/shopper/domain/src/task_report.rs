use crate::buying::advice::Advice;
use crate::choosing::pick::{Pick, Picked};
use crate::listing::ListingNumber;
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
    // what a ranking leads with
    Advice(Box<Advice>),
    // what its agent chose by its own judgement
    Pick(Pick),
}

impl ReportBody {
    pub fn words(&self) -> Option<&str> {
        match self {
            ReportBody::Words(words) => Some(words),
            ReportBody::Advice(_) | ReportBody::Pick(_) => None,
        }
    }

    pub fn advice(&self) -> Option<&Advice> {
        match self {
            ReportBody::Words(_) | ReportBody::Pick(_) => None,
            ReportBody::Advice(advice) => Some(advice),
        }
    }

    pub fn pick(&self) -> Option<&Pick> {
        match self {
            ReportBody::Words(_) | ReportBody::Advice(_) => None,
            ReportBody::Pick(pick) => Some(pick),
        }
    }

    // the offers it tells its person of, the one it is for first
    pub fn advised(&self) -> Vec<ListingNumber> {
        match self {
            ReportBody::Words(_) => Vec::new(),
            ReportBody::Advice(advice) => {
                advice.offers().iter().map(|offer| offer.listing()).collect()
            }
            ReportBody::Pick(pick) => pick.offers().iter().map(Picked::listing).collect(),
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
