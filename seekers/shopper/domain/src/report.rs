// one thing a page says, and who says it there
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

// a question, with what is said to it: nothing at all, as often as not
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    question: String,
    // what its claims come to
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

// what is known of a thing or of a kind of thing, by those who don't sell it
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

    // in the order they are told in
    pub fn claims(&self) -> impl Iterator<Item = &Claim> {
        self.answers.iter().flat_map(Answered::claims)
    }
}
