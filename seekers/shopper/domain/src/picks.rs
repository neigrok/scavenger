use crate::candidate::CandidateNumber;

// how well a thing suits its person as far as a glance tells, from 0, something else altogether, to 10
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fit(u8);

impl Fit {
    // under this, a thing isn't what they are after, or fails what they can't do without
    const WOULD_DO: Self = Self(4);

    pub fn new(fit: u8) -> Self {
        Self(fit)
    }

    pub fn would_do(self) -> bool {
        self >= Self::WOULD_DO
    }
}

// what was thought of a candidate at a glance
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glance {
    candidate: CandidateNumber,
    fit: Fit,
    why: String,
}

impl Glance {
    pub fn new(candidate: CandidateNumber, fit: Fit, why: &str) -> Self {
        Self {
            candidate,
            fit,
            why: why.to_owned(),
        }
    }

    pub fn candidate(&self) -> CandidateNumber {
        self.candidate
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// why some of the candidates weren't chosen, for all it was the reason for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassedOver {
    why: String,
    candidates: Vec<CandidateNumber>,
}

impl PassedOver {
    pub fn new(why: &str, candidates: Vec<CandidateNumber>) -> Self {
        Self {
            why: why.to_owned(),
            candidates,
        }
    }

    pub fn why(&self) -> &str {
        &self.why
    }

    pub fn candidates(&self) -> &[CandidateNumber] {
        &self.candidates
    }
}

// the candidates worth a close look, out of all that was found
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortlist {
    kept: Vec<CandidateNumber>,
    passed_over: Vec<PassedOver>,
}

impl Shortlist {
    // the most that are compared closely
    pub const MOST: usize = 10;

    pub fn new(kept: Vec<CandidateNumber>, passed_over: Vec<PassedOver>) -> Self {
        Self {
            kept: kept.into_iter().take(Self::MOST).collect(),
            passed_over,
        }
    }

    pub fn kept(&self) -> &[CandidateNumber] {
        &self.kept
    }

    pub fn passed_over(&self) -> &[PassedOver] {
        &self.passed_over
    }
}

// how a check stands for a thing on offer, as far as its listing tells
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    // its seller says so, and nobody else
    Claimed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    what: String,
    standing: Standing,
}

impl Checked {
    pub fn new(what: &str, standing: Standing) -> Self {
        Self {
            what: what.to_owned(),
            standing,
        }
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn standing(&self) -> Standing {
        self.standing
    }
}

// a candidate advised, with what speaks for and against it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    candidate: CandidateNumber,
    name: String,
    price: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    checks: Vec<Checked>,
}

impl Pick {
    pub fn new(candidate: CandidateNumber, name: &str, speaks_for: &str) -> Self {
        Self {
            candidate,
            name: name.to_owned(),
            price: None,
            speaks_for: speaks_for.to_owned(),
            speaks_against: None,
            checks: Vec::new(),
        }
    }

    pub fn with_price(self, price: Option<&str>) -> Self {
        Self {
            price: price.map(str::to_owned),
            ..self
        }
    }

    pub fn with_speaks_against(self, speaks_against: Option<&str>) -> Self {
        Self {
            speaks_against: speaks_against.map(str::to_owned),
            ..self
        }
    }

    pub fn with_checks(self, checks: Vec<Checked>) -> Self {
        Self { checks, ..self }
    }

    pub fn candidate(&self) -> CandidateNumber {
        self.candidate
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn price(&self) -> Option<&str> {
        self.price.as_deref()
    }

    pub fn speaks_for(&self) -> &str {
        &self.speaks_for
    }

    pub fn speaks_against(&self) -> Option<&str> {
        self.speaks_against.as_deref()
    }

    pub fn checks(&self) -> &[Checked] {
        &self.checks
    }
}

// the few candidates advised, best first, and why the rest weren't; none at all when nothing found would do
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picks {
    advice: String,
    picks: Vec<Pick>,
    passed_over: Vec<PassedOver>,
}

impl Picks {
    // people choose well between a few, and badly among many
    pub const MOST: usize = 5;

    pub fn new(advice: &str, picks: Vec<Pick>, passed_over: Vec<PassedOver>) -> Self {
        Self {
            advice: advice.to_owned(),
            picks: picks.into_iter().take(Self::MOST).collect(),
            passed_over,
        }
    }

    // what the sift had passed over comes after what the comparison did
    pub fn after(self, shortlist: &Shortlist) -> Self {
        let mut passed_over = self.passed_over;
        passed_over.extend(shortlist.passed_over.iter().cloned());

        Self {
            passed_over,
            ..self
        }
    }

    pub fn advice(&self) -> &str {
        &self.advice
    }

    pub fn picks(&self) -> &[Pick] {
        &self.picks
    }

    pub fn passed_over(&self) -> &[PassedOver] {
        &self.passed_over
    }
}

// what an errand came to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Picked(Picks),
    NothingFound,
    // a step it couldn't do without failed for good
    Failed,
}
