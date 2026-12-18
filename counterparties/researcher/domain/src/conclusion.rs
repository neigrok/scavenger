use crate::brief::Check;
use crate::dossier::Claim;
use crate::lookups::Lookups;

// one thing research found that bears on the choice, with the claims it rests on: a source is never a model's to write
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideLine {
    says: String,
    sources: Vec<Claim>,
}

impl GuideLine {
    pub fn new(says: &str, sources: Vec<Claim>) -> Self {
        Self {
            says: says.trim().to_owned(),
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

// a thing that would do, as it is searched for: its name, an order's content for it (docs/order-content.md), and the
// segment its market is read by (docs/market-orders.md §1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    name: String,
    terms: String,
    segment: Option<String>,
}

impl Want {
    pub fn new(name: &str, terms: &str, segment: Option<&str>) -> Self {
        Self {
            name: name.trim().to_owned(),
            terms: terms.to_owned(),
            segment: segment.map(str::to_owned),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn terms(&self) -> &str {
        &self.terms
    }

    pub fn segment(&self) -> Option<&str> {
        self.segment.as_deref()
    }
}

// what research came to: why, what to look for, what to check of each thing found, and what else matters to them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conclusion {
    guide: Vec<GuideLine>,
    wants: Vec<Want>,
    checks: Vec<Check>,
    notes: String,
}

impl Conclusion {
    pub fn new(guide: Vec<GuideLine>, wants: Vec<Want>, checks: Vec<Check>, notes: &str) -> Self {
        Self {
            guide,
            wants,
            checks,
            notes: notes.trim().to_owned(),
        }
    }

    pub fn guide(&self) -> &[GuideLine] {
        &self.guide
    }

    pub fn wants(&self) -> &[Want] {
        &self.wants
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }
}

// what a round came to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Researched {
    // more to look up before it can say
    More(Lookups),
    Concluded(Conclusion),
}
