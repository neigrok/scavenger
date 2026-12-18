use counterparty_domain::answer::Answer;

// how much a check weighs: what could hurt someone, what makes a thing useless if it fails, and the rest
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Safety,
    Must,
    Nice,
}

impl Weight {
    pub fn name(self) -> &'static str {
        match self {
            Weight::Safety => "safety",
            Weight::Must => "must",
            Weight::Nice => "nice",
        }
    }
}

// what to verify of each thing found: it is so or it isn't
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    what: String,
    weight: Weight,
}

impl Check {
    pub fn new(what: &str, weight: Weight) -> Self {
        Self {
            what: what.trim().to_owned(),
            weight,
        }
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn weight(&self) -> Weight {
        self.weight
    }
}

// what a research order asks: what someone is after, what matters to them, and what they check and keep in mind so far
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    want: String,
    brief: String,
    checks: Vec<Check>,
    notes: String,
}

impl Brief {
    pub fn new(want: &str, brief: &str, checks: Vec<Check>, notes: &str) -> Self {
        Self {
            want: want.trim().to_owned(),
            brief: brief.trim().to_owned(),
            checks,
            notes: notes.trim().to_owned(),
        }
    }

    pub fn want(&self) -> &str {
        &self.want
    }

    pub fn brief(&self) -> &str {
        &self.brief
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    pub fn answer(self) -> Answer<Brief> {
        if self.want.is_empty() {
            return Answer::No {
                reason: "The order doesn't say what someone is after.".to_owned(),
            };
        }

        Answer::Yes {
            reason: format!(
                "Finding out what would do for {}, by what is said of such things and what they cost.",
                self.want
            ),
            query: self,
        }
    }
}
