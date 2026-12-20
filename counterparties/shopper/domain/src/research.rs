use crate::goal::{GoalChange, NewWant};
use crate::needs::{Judged, Need};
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

// what research found of one thing it chose, need by need, which holds of every one of them on offer
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    // the want's name as research gave it
    name: String,
    judged: Vec<Judged>,
}

impl Assessment {
    pub fn new(name: &str, judged: Vec<Judged>) -> Self {
        Self {
            name: name.to_owned(),
            judged,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn judged(&self) -> &[Judged] {
        &self.judged
    }
}

// what research came to: the guide its person reads, what to look for and what was found of each, what they need, and
// what else matters to them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conclusion {
    guide: Vec<GuideLine>,
    wants: Vec<NewWant>,
    assessments: Vec<Assessment>,
    needs: Vec<Need>,
    notes: String,
}

impl Conclusion {
    pub fn new(
        guide: Vec<GuideLine>,
        wants: Vec<NewWant>,
        assessments: Vec<Assessment>,
        needs: Vec<Need>,
        notes: &str,
    ) -> Self {
        Self {
            guide,
            wants,
            assessments,
            needs,
            notes: notes.to_owned(),
        }
    }

    pub fn guide(&self) -> &[GuideLine] {
        &self.guide
    }

    pub fn wants(&self) -> &[NewWant] {
        &self.wants
    }

    pub fn assessments(&self) -> &[Assessment] {
        &self.assessments
    }

    // what it makes of the goal: the wants are added, and the needs and the notes are given anew
    pub fn change(&self) -> GoalChange {
        GoalChange {
            added: self.wants.clone(),
            needs: Some(self.needs.clone()),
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
    assessments: Vec<Assessment>,
}

impl Research {
    pub fn new() -> Self {
        Self::default()
    }

    // research as it was kept
    pub fn restored(guide: Option<Vec<GuideLine>>, assessments: Vec<Assessment>) -> Self {
        Self { guide, assessments }
    }

    pub fn concluded(self, conclusion: &Conclusion) -> Self {
        Self {
            guide: Some(conclusion.guide.clone()),
            assessments: conclusion.assessments.clone(),
        }
    }

    pub fn guide(&self) -> Option<&[GuideLine]> {
        self.guide.as_deref()
    }

    pub fn assessments(&self) -> &[Assessment] {
        &self.assessments
    }
}
