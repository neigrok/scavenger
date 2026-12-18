use counterparty_domain::answer::Answer;

// what an order wants to know of a thing, or of a kind of thing
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inquiry {
    about: String,
    questions: Vec<String>,
}

impl Inquiry {
    // past this many the searches outlast a person's patience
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

    pub fn answer(self) -> Answer<Inquiry> {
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
            reason: format!(
                "Looking up what owners, tests and authorities say about {}.",
                self.about
            ),
            query: self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inquiry_needs_a_thing_and_a_few_questions_about_it() {
        let asked = |about: &str, questions: &[&str]| {
            let questions = questions.iter().map(|&question| question.to_owned());
            let answer = Inquiry::new(about, &questions.collect::<Vec<_>>()).answer();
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
                    "Looking up what owners, tests and authorities say about Big stroller."
                        .to_owned()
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
}
