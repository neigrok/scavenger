use async_trait::async_trait;
use shopper_domain::candidate::{Candidate, CandidateNumber};
use shopper_domain::goal::{Goal, Want};
use shopper_domain::market::MarketText;
use shopper_domain::picks::{Glance, Picks};
use shopper_domain::report::Report;
use shopper_domain::research::{Research, Researched};

// a candidate as a model reads it: the wants it was found for, and its text as its counterparty delivered it
pub struct Thing<'a> {
    candidate: &'a Candidate,
    wants: Vec<&'a Want>,
    text: String,
}

impl<'a> Thing<'a> {
    pub fn new(candidate: &'a Candidate, wants: Vec<&'a Want>, text: String) -> Self {
        Self {
            candidate,
            wants,
            text,
        }
    }

    pub fn candidate(&self) -> &'a Candidate {
        self.candidate
    }

    pub fn wants(&self) -> &[&'a Want] {
        &self.wants
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

// a segment's market as a model reads it: how the things it prices are called, and the market as its counterparty wrote it
pub struct SegmentMarket<'a> {
    names: Vec<&'a str>,
    text: MarketText,
}

impl<'a> SegmentMarket<'a> {
    pub fn new(names: Vec<&'a str>, text: MarketText) -> Self {
        Self { names, text }
    }

    pub fn names(&self) -> &[&'a str] {
        &self.names
    }

    pub fn text(&self) -> &MarketText {
        &self.text
    }
}

// what there is to choose from, and for what
pub struct Case<'a> {
    goal: &'a Goal,
    things: Vec<Thing<'a>>,
    // what the person was shown before and pressed ❌ on
    turned_down: Vec<&'a Candidate>,
    // what those who don't sell such things say of them
    reports: Vec<&'a Report>,
    // what such things are offered for
    markets: Vec<SegmentMarket<'a>>,
    // in a round of a watch, the things found since the person was shown the others
    news: Vec<CandidateNumber>,
}

impl<'a> Case<'a> {
    pub fn new(goal: &'a Goal, things: Vec<Thing<'a>>, turned_down: Vec<&'a Candidate>) -> Self {
        Self {
            goal,
            things,
            turned_down,
            reports: Vec::new(),
            markets: Vec::new(),
            news: Vec::new(),
        }
    }

    pub fn with_reports(self, reports: Vec<&'a Report>) -> Self {
        Self { reports, ..self }
    }

    pub fn with_markets(self, markets: Vec<SegmentMarket<'a>>) -> Self {
        Self { markets, ..self }
    }

    pub fn with_news(self, news: Vec<CandidateNumber>) -> Self {
        Self { news, ..self }
    }

    pub fn goal(&self) -> &'a Goal {
        self.goal
    }

    pub fn things(&self) -> &[Thing<'a>] {
        &self.things
    }

    pub fn turned_down(&self) -> &[&'a Candidate] {
        &self.turned_down
    }

    pub fn reports(&self) -> &[&'a Report] {
        &self.reports
    }

    pub fn markets(&self) -> &[SegmentMarket<'a>] {
        &self.markets
    }

    pub fn news(&self) -> &[CandidateNumber] {
        &self.news
    }
}

// what a round of research reads: what its person is after, and all that the rounds before it brought
pub struct Dossier<'a> {
    goal: &'a Goal,
    round: u32,
    // what those who don't sell such things say of them
    reports: Vec<&'a Report>,
    // what such things are offered for here
    markets: Vec<SegmentMarket<'a>>,
}

impl<'a> Dossier<'a> {
    pub fn new(goal: &'a Goal, round: u32) -> Self {
        Self {
            goal,
            round,
            reports: Vec::new(),
            markets: Vec::new(),
        }
    }

    pub fn with_reports(self, reports: Vec<&'a Report>) -> Self {
        Self { reports, ..self }
    }

    pub fn with_markets(self, markets: Vec<SegmentMarket<'a>>) -> Self {
        Self { markets, ..self }
    }

    pub fn goal(&self) -> &'a Goal {
        self.goal
    }

    pub fn round(&self) -> u32 {
        self.round
    }

    // it has to conclude, whatever it would rather look up
    pub fn is_last(&self) -> bool {
        Research::is_last(self.round)
    }

    pub fn reports(&self) -> &[&'a Report] {
        &self.reports
    }

    pub fn markets(&self) -> &[SegmentMarket<'a>] {
        &self.markets
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the model can't {doing}: {reason}")]
pub struct ModelError {
    doing: String,
    reason: String,
}

impl ModelError {
    pub fn new(doing: &str, reason: &str) -> Self {
        Self {
            doing: doing.to_owned(),
            reason: reason.to_owned(),
        }
    }
}

// tells of each of many how well it suits, at a glance
#[async_trait]
pub trait Sifter: Send + Sync {
    async fn sift(&self, case: &Case<'_>) -> Result<Vec<Glance>, ModelError>;
}

// reads a few closely, each against the others, and advises
#[async_trait]
pub trait Comparer: Send + Sync {
    async fn compare(&self, case: &Case<'_>) -> Result<Picks, ModelError>;
}

// finds out, a round at a time, what would do for someone who said what matters and named no thing: it asks for more,
// or concludes; in the last round it concludes
#[async_trait]
pub trait Researcher: Send + Sync {
    async fn research(&self, dossier: &Dossier<'_>) -> Result<Researched, ModelError>;
}
