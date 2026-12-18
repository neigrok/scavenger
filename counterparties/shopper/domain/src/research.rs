use crate::goal::{Check, GoalChange, NewWant};
use crate::report::Claim;

// one thing research found that bears on the choice, with the claims it rests on: a source is never a model's to write
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideLine {
    says: String,
    sources: Vec<Claim>,
}

impl GuideLine {
    pub fn new(says: &str, sources: Vec<Claim>) -> Self {
        Self {
            says: says.to_owned(),
            sources,
        }
    }

    pub fn says(&self) -> &str {
        &self.says
    }

    pub fn sources(&self) -> &[Claim] {
        &self.sources
    }
}

// what research came to: the guide its person reads, what to look for, and what to check of each thing found
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conclusion {
    guide: Vec<GuideLine>,
    wants: Vec<NewWant>,
    checks: Vec<Check>,
    notes: String,
}

impl Conclusion {
    pub fn new(
        guide: Vec<GuideLine>,
        wants: Vec<NewWant>,
        checks: Vec<Check>,
        notes: &str,
    ) -> Self {
        Self {
            guide,
            wants,
            checks,
            notes: notes.to_owned(),
        }
    }

    pub fn guide(&self) -> &[GuideLine] {
        &self.guide
    }

    pub fn wants(&self) -> &[NewWant] {
        &self.wants
    }

    // what it makes of the goal: the wants are added, and the checks and the notes are given anew
    pub fn change(&self) -> GoalChange {
        GoalChange {
            added: self.wants.clone(),
            checks: Some(self.checks.clone()),
            notes: Some(self.notes.clone()),
            ..GoalChange::default()
        }
    }
}

// how an errand finds out what to look for, when its person said what matters and named no thing: it places a research
// order, which the counterparty that takes it answers with a conclusion (docs/research-orders.md)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Research {
    // once it concluded
    guide: Option<Vec<GuideLine>>,
}

impl Research {
    pub fn new() -> Self {
        Self::default()
    }

    // research as it was kept
    pub fn restored(guide: Option<Vec<GuideLine>>) -> Self {
        Self { guide }
    }

    pub fn concluded(self, guide: &[GuideLine]) -> Self {
        Self {
            guide: Some(guide.to_vec()),
        }
    }

    pub fn guide(&self) -> Option<&[GuideLine]> {
        self.guide.as_deref()
    }
}
