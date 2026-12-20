use counterparty_domain::answer::Answer;

// how much a need weighs: what could hurt someone, what makes a thing useless without it, and what is good to have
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

// one thing the person needs of what they buy, how much it weighs, and why it matters to them: what they said, or what
// follows from who they are and how they will use it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    what: String,
    weight: Weight,
    why: String,
}

impl Need {
    pub fn new(what: &str, weight: Weight, why: &str) -> Self {
        Self {
            what: what.trim().to_owned(),
            weight,
            why: why.trim().to_owned(),
        }
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn weight(&self) -> Weight {
        self.weight
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// what a research order asks: what someone is after, what matters to them, what they need of it and what else to keep
// in mind so far
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    want: String,
    brief: String,
    needs: Vec<Need>,
    notes: String,
}

impl Brief {
    pub fn new(want: &str, brief: &str, needs: Vec<Need>, notes: &str) -> Self {
        Self {
            want: want.trim().to_owned(),
            brief: brief.trim().to_owned(),
            needs,
            notes: notes.trim().to_owned(),
        }
    }

    pub fn want(&self) -> &str {
        &self.want
    }

    pub fn brief(&self) -> &str {
        &self.brief
    }

    pub fn needs(&self) -> &[Need] {
        &self.needs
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
