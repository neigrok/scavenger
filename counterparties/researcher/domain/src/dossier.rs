use crate::brief::Brief;
use crate::lookups::Lookups;
use crate::rounds::Round;

// what someone says of a thing, and where it can be looked at
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    says: String,
    who: String,
    when: Option<String>,
    url: String,
}

impl Claim {
    pub fn new(says: &str, who: &str, when: Option<&str>, url: &str) -> Self {
        Self {
            says: says.to_owned(),
            who: who.to_owned(),
            when: when.map(str::to_owned),
            url: url.to_owned(),
        }
    }

    pub fn says(&self) -> &str {
        &self.says
    }

    pub fn who(&self) -> &str {
        &self.who
    }

    pub fn when(&self) -> Option<&str> {
        self.when.as_deref()
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

// a question as a report answered it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    question: String,
    in_short: Option<String>,
    claims: Vec<Claim>,
}

impl Answered {
    pub fn new(question: &str, in_short: Option<&str>, claims: Vec<Claim>) -> Self {
        Self {
            question: question.to_owned(),
            in_short: in_short.map(str::to_owned),
            claims,
        }
    }

    pub fn question(&self) -> &str {
        &self.question
    }

    pub fn in_short(&self) -> Option<&str> {
        self.in_short.as_deref()
    }

    pub fn claims(&self) -> &[Claim] {
        &self.claims
    }
}

// what the web says of a thing, as a report order was answered (docs/report-orders.md §3)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    about: String,
    answers: Vec<Answered>,
}

impl Report {
    pub fn new(about: &str, answers: Vec<Answered>) -> Self {
        Self {
            about: about.to_owned(),
            answers,
        }
    }

    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn answers(&self) -> &[Answered] {
        &self.answers
    }
}

// a market as a counterparty told it (docs/market-orders.md §3.1): what it is of, then a line per listing, cheapest first
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketText {
    text: String,
}

impl MarketText {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

// what came of a lookup
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Report(Report),
    Market(MarketText),
}

// what a round reads: what research is for, which round it is, what all rounds asked for, and all that came of it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dossier {
    brief: Brief,
    round: Round,
    asked: Lookups,
    found: Vec<Found>,
}

impl Dossier {
    pub fn new(brief: &Brief, round: Round, asked: Lookups, found: Vec<Found>) -> Self {
        Self {
            brief: brief.clone(),
            round,
            asked,
            found,
        }
    }

    pub fn brief(&self) -> &Brief {
        &self.brief
    }

    pub fn round(&self) -> Round {
        self.round
    }

    pub fn asked(&self) -> &Lookups {
        &self.asked
    }

    pub fn reports(&self) -> Vec<&Report> {
        let reports = self.found.iter().map(|found| match found {
            Found::Report(report) => Some(report),
            Found::Market(_) => None,
        });

        reports.flatten().collect()
    }

    pub fn markets(&self) -> Vec<&MarketText> {
        let markets = self.found.iter().map(|found| match found {
            Found::Report(_) => None,
            Found::Market(market) => Some(market),
        });

        markets.flatten().collect()
    }

    // all reports' claims, in their order: a round cites each by its place here, from one
    pub fn claims(&self) -> Vec<&Claim> {
        let reports = self.reports().into_iter();

        reports.flat_map(Report::answers).flat_map(Answered::claims).collect()
    }

    pub fn claim(&self, number: usize) -> Option<&Claim> {
        self.claims().get(number.checked_sub(1)?).copied()
    }
}
