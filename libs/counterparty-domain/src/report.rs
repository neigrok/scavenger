use std::collections::BTreeSet;

use crate::answer::Answer;

// what a report order wants to know of a thing, or of a kind of thing (docs/report-orders.md §1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inquiry {
    about: String,
    questions: Vec<String>,
}

impl Inquiry {
    // past this many a report outlasts a person's patience
    pub const MOST_QUESTIONS: usize = 6;

    pub fn new(about: &str, questions: &[String]) -> Self {
        let questions = questions
            .iter()
            .map(|question| question.trim().to_owned())
            .filter(|question| !question.is_empty())
            .collect();

        Self {
            about: about.trim().to_owned(),
            questions,
        }
    }

    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn questions(&self) -> &[String] {
        &self.questions
    }

    // a yes looks up what those a counterparty listens to say: "owners, tests and authorities"
    pub fn answer(self, heard: &str) -> Answer<Inquiry> {
        if self.about.is_empty() {
            return Answer::No {
                reason: "The order doesn't say what to look up.".to_owned(),
            };
        }

        if self.questions.is_empty() {
            return Answer::No {
                reason: format!("The order asks no question about {}.", self.about),
            };
        }

        if self.questions.len() > Self::MOST_QUESTIONS {
            return Answer::No {
                reason: format!(
                    "The order asks {} questions, and a report answers {} at most.",
                    self.questions.len(),
                    Self::MOST_QUESTIONS
                ),
            };
        }

        Answer::Yes {
            reason: format!("Looking up what {heard} say about {}.", self.about),
            query: self,
        }
    }
}

// what a source is searched for, three at most, none twice
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searches {
    queries: Vec<String>,
}

impl Searches {
    // each one is waited for, and what it brings is read
    const MOST: usize = 3;

    // the thing as the order names it, then what the questions call for, as the model wrote it. The thing comes first,
    // so a search is made whatever the model writes: for a source that ranks what it finds by how well it fits
    pub fn new(inquiry: &Inquiry, written: &[String]) -> Self {
        let queries = [inquiry.about().to_owned()].into_iter().chain(written.iter().cloned());

        Self::distinct(queries.collect())
    }

    // what the model wrote, and the thing as the order names it only when it wrote nothing: for a source that finds
    // what holds every word, where an order's long name finds nothing
    pub fn written(inquiry: &Inquiry, written: &[String]) -> Self {
        let queries = match written.iter().any(|query| !query.trim().is_empty()) {
            true => written.to_vec(),
            false => vec![inquiry.about().to_owned()],
        };

        Self::distinct(queries)
    }

    // the queries given, whitespace collapsed, in order
    pub fn distinct(queries: Vec<String>) -> Self {
        let mut seen = BTreeSet::new();
        let queries = queries
            .into_iter()
            .map(|query| query.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|query| !query.is_empty() && seen.insert(query.to_lowercase()))
            .take(Self::MOST);

        Self {
            queries: queries.collect(),
        }
    }

    pub fn queries(&self) -> &[String] {
        &self.queries
    }
}

// one thing said, who says it, and the address where it is said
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

// what a counterparty read, which a claim has to stand on: one that points anywhere else was remembered or made up
pub trait Grounds {
    // a claim as a model proposes it, pointing at what it stands on in its own way: an address, a video and a moment
    type Proposed;

    // the claim as it stands on what was read, or none when it points at nothing that was
    fn claim(&self, proposed: &Self::Proposed) -> Option<Claim>;
}

// an answer proposed to a question, which is told by its place among the inquiry's, from 1
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposed<C> {
    question: usize,
    in_short: String,
    claims: Vec<C>,
}

impl<C> Proposed<C> {
    pub fn new(question: usize, in_short: &str, claims: Vec<C>) -> Self {
        Self {
            question,
            in_short: in_short.to_owned(),
            claims,
        }
    }
}

// a model that breaks off midway leaves claims and doesn't say what they come to: what it has is no report
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the report breaks off at question {question}: it has claims, and no answer in short")]
pub struct Unfinished {
    question: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    question: String,
    // none without a claim to rest on
    in_short: Option<String>,
    claims: Vec<Claim>,
}

impl Answered {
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

// every question of an inquiry in its order, each with what was found: maybe nothing (docs/report-orders.md §3)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    about: String,
    answers: Vec<Answered>,
}

impl Report {
    const MOST_CLAIMS: usize = 4;

    pub fn new<G: Grounds>(
        inquiry: &Inquiry,
        proposed: &[Proposed<G::Proposed>],
        grounds: &G,
    ) -> Result<Self, Unfinished> {
        let broken_off = proposed
            .iter()
            .find(|proposed| proposed.in_short.trim().is_empty() && !proposed.claims.is_empty());
        if let Some(proposed) = broken_off {
            return Err(Unfinished {
                question: proposed.question,
            });
        }

        let answers = inquiry.questions().iter().zip(1..).map(|(question, number)| {
            let proposed = proposed.iter().find(|proposed| proposed.question == number);
            let claims = proposed
                .iter()
                .flat_map(|proposed| &proposed.claims)
                .filter_map(|claim| grounds.claim(claim))
                .take(Self::MOST_CLAIMS)
                .collect::<Vec<_>>();

            let in_short = proposed.map(|proposed| proposed.in_short.trim().to_owned());
            let in_short = in_short.filter(|_| !claims.is_empty());

            Answered {
                question: question.clone(),
                in_short,
                claims,
            }
        });

        Ok(Self {
            about: inquiry.about().to_owned(),
            answers: answers.collect(),
        })
    }

    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn answers(&self) -> &[Answered] {
        &self.answers
    }

    pub fn claims(&self) -> usize {
        self.answers.iter().map(|answered| answered.claims.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Pages(BTreeSet<&'static str>);

    impl Grounds for Pages {
        type Proposed = Claim;

        fn claim(&self, proposed: &Claim) -> Option<Claim> {
            self.0.contains(proposed.url()).then(|| proposed.clone())
        }
    }

    #[test]
    fn an_inquiry_needs_a_thing_and_a_few_questions_about_it() {
        let asked = |about: &str, questions: &[&str]| {
            let questions = questions.iter().map(|&question| question.to_owned());
            let inquiry = Inquiry::new(about, &questions.collect::<Vec<_>>());
            let answer = inquiry.answer("owners and tests");
            let questions = answer.query().map(|inquiry| inquiry.questions().len());

            (questions, answer.reason().to_owned())
        };

        let answers = [
            asked("Big stroller", &["Was it recalled?", " "]),
            asked(" ", &["Was it recalled?"]),
            asked("Big stroller", &[""]),
            asked("Big stroller", &["Why?"; 7]),
        ];

        assert_eq!(
            answers,
            [
                (
                    Some(1),
                    "Looking up what owners and tests say about Big stroller.".to_owned()
                ),
                (None, "The order doesn't say what to look up.".to_owned()),
                (
                    None,
                    "The order asks no question about Big stroller.".to_owned()
                ),
                (
                    None,
                    "The order asks 7 questions, and a report answers 6 at most.".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn the_thing_is_searched_first_and_the_written_searches_after_it_three_at_most_and_none_twice()
    {
        let inquiry = Inquiry::new("Big stroller", &["Was it recalled?".to_owned()]);
        let written = [
            " big  STROLLER ",
            "big stroller recall",
            "",
            "big stroller fold",
            "big stroller wheel",
        ];

        let searches = Searches::new(&inquiry, &written.map(str::to_owned));

        assert_eq!(
            searches.queries(),
            ["Big stroller", "big stroller recall", "big stroller fold"]
        );
    }

    #[test]
    fn written_searches_stand_alone_and_the_thing_is_searched_only_when_none_was_written() {
        let inquiry = Inquiry::new(
            "Big stroller (used, in Dubai)",
            &["Was it recalled?".to_owned()],
        );
        let written =
            ["big stroller recall", "  ", "subreddit:dubai big stroller"].map(str::to_owned);

        let searches = Searches::written(&inquiry, &written);
        let unwritten = Searches::written(&inquiry, &["".to_owned()]);

        assert_eq!(
            searches.queries(),
            ["big stroller recall", "subreddit:dubai big stroller"]
        );
        assert_eq!(unwritten.queries(), ["Big stroller (used, in Dubai)"]);
    }

    #[test]
    fn a_report_answers_each_question_with_four_claims_at_most_that_stand_on_what_was_read() {
        let questions = ["Was it recalled?", "What breaks?", "Is it heavy?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let pages = Pages(BTreeSet::from(["https://a.test/1"]));
        let claim = |says: &str, url: &str| Claim::new(says, "owners", None, url);
        let proposed = [
            Proposed::new(
                2,
                "The wheel, mostly.",
                vec![
                    claim("the wheel", "https://a.test/1"),
                    claim("the brake", "https://made-up.test/2"),
                    claim("the hood", "https://a.test/1"),
                    claim("the frame", "https://a.test/1"),
                    claim("the strap", "https://a.test/1"),
                    claim("the basket", "https://a.test/1"),
                ],
            ),
            Proposed::new(
                1,
                "It was.",
                vec![claim("in 2020", "https://made-up.test/2")],
            ),
            Proposed::new(9, "Yes.", vec![claim("nobody asked", "https://a.test/1")]),
        ];

        let report = Report::new(&inquiry, &proposed, &pages).unwrap();
        let answers = report.answers().iter().map(|answered| {
            let claims = answered.claims().iter().map(Claim::says);
            (
                answered.question(),
                answered.in_short(),
                claims.collect::<Vec<_>>(),
            )
        });

        assert_eq!(
            answers.collect::<Vec<_>>(),
            [
                ("Was it recalled?", None, vec![]),
                (
                    "What breaks?",
                    Some("The wheel, mostly."),
                    vec!["the wheel", "the hood", "the frame", "the strap"]
                ),
                ("Is it heavy?", None, vec![]),
            ]
        );
    }

    #[test]
    fn claims_without_what_they_come_to_are_an_unfinished_report() {
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let pages = Pages(BTreeSet::from(["https://a.test/1"]));
        let recalled = Claim::new("1,000 were.", "A recall", None, "https://a.test/1");
        let nothing = Proposed::new(2, "", Vec::new());

        let broken_off = [Proposed::new(1, " ", vec![recalled]), nothing.clone()];
        let found_nothing = [Proposed::new(1, "", Vec::new()), nothing];

        assert_eq!(
            Report::new(&inquiry, &broken_off, &pages),
            Err(Unfinished { question: 1 })
        );
        assert_eq!(
            Report::new(&inquiry, &found_nothing, &pages).unwrap().claims(),
            0
        );
    }
}
