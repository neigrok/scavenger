use time::Duration;

use crate::goal::{Check, GoalChange, NewInquiry, NewWant};
use crate::market::NamedSegment;
use crate::report::Claim;

// what a round of research asks for: what those who know such things say of them, and what they are offered for here
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookups {
    inquiries: Vec<NewInquiry>,
    markets: Vec<NamedSegment>,
}

impl Lookups {
    pub fn new(inquiries: Vec<NewInquiry>, markets: Vec<NamedSegment>) -> Self {
        Self { inquiries, markets }
    }

    pub fn inquiries(&self) -> &[NewInquiry] {
        &self.inquiries
    }

    pub fn markets(&self) -> &[NamedSegment] {
        &self.markets
    }
}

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

// what a round of research brought
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Researched {
    // more to look up before it can say
    More(Lookups),
    Concluded(Conclusion),
}

// how an errand finds out what to look for, when its person said what matters and named no thing: in rounds, each of
// which reads what the ones before it brought and asks every counterparty that can answer for more, until one concludes
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Research {
    // the markets its rounds read, beside those of its wants
    markets: Vec<NamedSegment>,
    // once it concluded
    guide: Option<Vec<GuideLine>>,
}

impl Research {
    // the round that has to conclude, whatever it would rather look up
    pub const LAST_ROUND: u32 = 4;
    // how long what a round asked for is waited for, before the next reads whatever came
    pub const PATIENCE: Duration = Duration::minutes(3);

    pub fn new() -> Self {
        Self::default()
    }

    // research as it was kept
    pub fn restored(markets: Vec<NamedSegment>, guide: Option<Vec<GuideLine>>) -> Self {
        Self { markets, guide }
    }

    // the markets a round asked for, each read once
    pub fn reading(self, markets: &[NamedSegment]) -> Self {
        let mut read = self.markets;
        for market in markets {
            if read.iter().all(|known| known.segment() != market.segment()) {
                read.push(market.clone());
            }
        }

        Self {
            markets: read,
            ..self
        }
    }

    pub fn concluded(self, guide: &[GuideLine]) -> Self {
        Self {
            guide: Some(guide.to_vec()),
            ..self
        }
    }

    pub fn is_last(round: u32) -> bool {
        round >= Self::LAST_ROUND
    }

    pub fn markets(&self) -> &[NamedSegment] {
        &self.markets
    }

    pub fn guide(&self) -> Option<&[GuideLine]> {
        self.guide.as_deref()
    }
}
