use std::collections::{BTreeMap, BTreeSet};

use crate::inquiry::Inquiry;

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

// an answer proposed to a question, which is told by its place among the inquiry's, from 1
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposed {
    question: usize,
    in_short: String,
    claims: Vec<Claim>,
}

impl Proposed {
    pub fn new(question: usize, in_short: &str, claims: Vec<Claim>) -> Self {
        Self {
            question,
            in_short: in_short.to_owned(),
            claims,
        }
    }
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

// every question of an inquiry in its order, each with what was found: maybe nothing
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    about: String,
    answers: Vec<Answered>,
}

impl Report {
    const MOST_CLAIMS: usize = 4;

    // a claim stands only on a page that was brought: one that cites any other was remembered or made up
    pub fn new(inquiry: &Inquiry, proposed: &[Proposed], pages: &BTreeSet<String>) -> Self {
        // a page is the same one however much of its address's start and end was left out
        let bare = |url: &str| {
            let url = url.trim_start_matches("https://").trim_start_matches("http://");
            url.trim_start_matches("www.").trim_end_matches('/').to_owned()
        };
        let pages = pages.iter().map(|page| (bare(page), page)).collect::<BTreeMap<_, _>>();

        let answers = inquiry.questions().iter().zip(1..).map(|(question, number)| {
            let proposed = proposed.iter().find(|proposed| proposed.question == number);
            let claims = proposed
                .iter()
                .flat_map(|proposed| &proposed.claims)
                .filter_map(|claim| {
                    let page = pages.get(&bare(claim.url()))?;

                    Some(Claim {
                        url: (*page).clone(),
                        ..claim.clone()
                    })
                })
                .take(Self::MOST_CLAIMS)
                .collect::<Vec<_>>();

            let in_short = proposed.map(|proposed| proposed.in_short.trim().to_owned());
            let in_short = in_short.filter(|short| !short.is_empty() && !claims.is_empty());

            Answered {
                question: question.clone(),
                in_short,
                claims,
            }
        });

        Self {
            about: inquiry.about().to_owned(),
            answers: answers.collect(),
        }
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

    #[test]
    fn a_report_answers_each_question_with_four_claims_at_most_from_the_pages_brought() {
        let questions = ["Was it recalled?", "What breaks?", "Is it heavy?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let pages = BTreeSet::from(["https://www.a.test/1".to_owned()]);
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

        let report = Report::new(&inquiry, &proposed, &pages);
        let answers = report.answers().iter().map(|answered| {
            let claims = answered.claims().iter().map(|claim| (claim.says(), claim.url()));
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
                    ["the wheel", "the hood", "the frame", "the strap"]
                        .map(|says| (says, "https://www.a.test/1"))
                        .to_vec()
                ),
                ("Is it heavy?", None, vec![]),
            ]
        );
    }
}
