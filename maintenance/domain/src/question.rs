use thiserror::Error;
use uuid::Uuid;

use crate::batch::{Batch, Write};
use crate::ids::{ChatMessage, ClientId, QuestionId, QuestionKey, SaidId};
use crate::said::{Said, What};

// how a question is answered
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Form {
    // in the operator's own words; a secret one, as a password, is wiped from the chat once read
    Written { secret: bool },
    // by pressing one of its choices
    Chosen { choices: Vec<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionState {
    Open,
    Answered,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Unanswerable {
    #[error("it is answered already")]
    AnsweredAlready,
    #[error("it is answered by pressing one of its buttons, not in words")]
    ByButton,
    #[error("it is answered in words, and has no buttons")]
    InWords,
    #[error("it has {choices} choices, and no choice {choice}")]
    NoSuchChoice { choice: usize, choices: usize },
}

// a press of one of a question's buttons, as the button's data names it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    question: QuestionId,
    index: usize,
}

impl Choice {
    pub fn new(question: QuestionId, index: usize) -> Self {
        Self { question, index }
    }

    // Telegram gives a button 64 bytes of data: "a/", a question's id and the choice's number fit
    pub fn data(&self) -> String {
        format!("a/{}/{}", self.question.uuid(), self.index)
    }

    pub fn parsed(data: &str) -> Option<Self> {
        let named = data.strip_prefix("a/")?;
        let (question, index) = named.split_once('/')?;
        let question = Uuid::parse_str(question).ok()?;
        let index = index.parse().ok()?;

        Some(Self::new(QuestionId::from_uuid(question), index))
    }

    pub fn question(&self) -> QuestionId {
        self.question
    }

    pub fn index(&self) -> usize {
        self.index
    }
}

// something a service asked the operator, shown in their chat until it is answered
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    id: QuestionId,
    asker: ClientId,
    key: QuestionKey,
    text: String,
    form: Form,
    shown: Option<ChatMessage>,
    state: QuestionState,
    version: u32,
}

// what a question comes to when it is asked again by its key
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskedAgain {
    // still waiting for its answer, or its answer for its asker
    Stands,
    // to be shown and answered as if it were never asked
    Anew(Question),
    // its buttons in the chat would answer something else
    InAnotherForm,
}

// a question answered, and its answer said to its asker
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    question: Question,
    said: Said,
}

impl Question {
    pub fn new(asker: ClientId, key: QuestionKey, text: &str, form: Form) -> Self {
        Self {
            id: QuestionId::new(&asker, &key),
            asker,
            key,
            text: text.to_owned(),
            form,
            shown: None,
            state: QuestionState::Open,
            version: 1,
        }
    }

    pub fn restored(
        asker: ClientId,
        key: QuestionKey,
        text: &str,
        form: Form,
        shown: Option<ChatMessage>,
        state: QuestionState,
        version: u32,
    ) -> Self {
        Self {
            shown,
            state,
            version,
            ..Self::new(asker, key, text, form)
        }
    }

    pub fn id(&self) -> QuestionId {
        self.id
    }

    pub fn asker(&self) -> &ClientId {
        &self.asker
    }

    pub fn key(&self) -> &QuestionKey {
        &self.key
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn form(&self) -> &Form {
        &self.form
    }

    pub fn shown(&self) -> Option<ChatMessage> {
        self.shown
    }

    pub fn state(&self) -> QuestionState {
        self.state
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn is_secret(&self) -> bool {
        match &self.form {
            Form::Written { secret } => *secret,
            Form::Chosen { .. } => false,
        }
    }

    // an answer its asker has read is spent: asked again, the asker no longer has it
    pub fn asked_again(&self, again: &Question, unread_answer: Option<&Said>) -> AskedAgain {
        match self.state {
            QuestionState::Open if self.form != again.form => AskedAgain::InAnotherForm,
            QuestionState::Open if self.text == again.text => AskedAgain::Stands,
            QuestionState::Answered if unread_answer.is_some() => AskedAgain::Stands,
            QuestionState::Open | QuestionState::Answered => AskedAgain::Anew(Self {
                version: self.version + 1,
                ..again.clone()
            }),
        }
    }

    // a button for each choice, by the choice's words; none for a question answered in words
    pub fn buttons(&self) -> Vec<(String, Choice)> {
        match &self.form {
            Form::Written { .. } => Vec::new(),
            Form::Chosen { choices } => {
                let numbered = choices.iter().enumerate();
                numbered
                    .map(|(index, choice)| (choice.clone(), Choice::new(self.id, index)))
                    .collect()
            }
        }
    }

    pub fn shown_as(self, message: ChatMessage) -> Self {
        Self {
            shown: Some(message),
            version: self.version + 1,
            ..self
        }
    }

    pub fn answered_in_words(self, words: &str) -> Result<Answered, Unanswerable> {
        match self.state {
            QuestionState::Answered => return Err(Unanswerable::AnsweredAlready),
            QuestionState::Open => {}
        }

        match &self.form {
            Form::Written { .. } => Ok(self.answered(words)),
            Form::Chosen { .. } => Err(Unanswerable::ByButton),
        }
    }

    pub fn answered_by(self, choice: usize) -> Result<Answered, Unanswerable> {
        match self.state {
            QuestionState::Answered => return Err(Unanswerable::AnsweredAlready),
            QuestionState::Open => {}
        }

        let Form::Chosen { choices } = &self.form else {
            return Err(Unanswerable::InWords);
        };
        let Some(chosen) = choices.get(choice).cloned() else {
            return Err(Unanswerable::NoSuchChoice {
                choice,
                choices: choices.len(),
            });
        };

        Ok(self.answered(&chosen))
    }

    // the one way a question is answered, in words or by a press
    fn answered(self, answer: &str) -> Answered {
        let what = What::Answer {
            key: self.key.clone(),
            answer: answer.to_owned(),
        };
        let said = Said::new(SaidId::answering(self.id), self.asker.clone(), what);

        let question = Self {
            state: QuestionState::Answered,
            version: self.version + 1,
            ..self
        };

        Answered { question, said }
    }
}

impl Answered {
    pub fn question(&self) -> &Question {
        &self.question
    }

    pub fn said(&self) -> &Said {
        &self.said
    }

    // the answer as the chat may show it: a secret one never is
    pub fn shown_answer(&self) -> Option<&str> {
        match self.said.what() {
            What::Answer { .. } if self.question.is_secret() => None,
            What::Answer { answer, .. } => Some(answer),
            What::Command { .. } => unreachable!("a question's answer is said as an answer"),
        }
    }

    pub fn batch(&self) -> Batch {
        let mut batch = Batch::new();
        batch.write(Write::ChangedQuestion(self.question.clone()));
        batch.write(Write::Said(self.said.clone()));

        batch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(key: &str, form: Form) -> Question {
        let shopper = ClientId::new("shopper");
        let key = QuestionKey::new(key).unwrap();

        Question::new(shopper, key, "John Doe asks to use the shopper", form)
            .shown_as(ChatMessage::new(10))
    }

    #[test]
    fn a_press_answers_a_question_once_with_the_words_of_its_choice_and_says_so_to_its_asker() {
        let access = asked(
            "access-100",
            Form::Chosen {
                choices: vec!["Let in".to_owned(), "Turn away".to_owned()],
            },
        );
        let buttons = access.buttons();

        let answered = access.clone().answered_by(0).unwrap();
        let again = answered.question().clone().answered_by(1);
        let out_of_range = access.clone().answered_by(2);
        let in_words = access.answered_in_words("yes");

        assert_eq!(
            buttons.iter().map(|(words, _)| words.as_str()).collect::<Vec<_>>(),
            ["Let in", "Turn away"]
        );
        assert_eq!(answered.question().state(), QuestionState::Answered);
        assert_eq!(answered.question().version(), 3);
        assert_eq!(
            answered.said(),
            &Said::new(
                SaidId::answering(answered.question().id()),
                ClientId::new("shopper"),
                What::Answer {
                    key: QuestionKey::new("access-100").unwrap(),
                    answer: "Let in".to_owned(),
                },
            )
        );
        assert_eq!(answered.shown_answer(), Some("Let in"));
        assert_eq!(again, Err(Unanswerable::AnsweredAlready));
        assert_eq!(
            out_of_range,
            Err(Unanswerable::NoSuchChoice {
                choice: 2,
                choices: 2
            })
        );
        assert_eq!(in_words, Err(Unanswerable::ByButton));
    }

    #[test]
    fn a_secret_answer_is_said_to_its_asker_and_never_shown() {
        let code = asked("code-1", Form::Written { secret: true });

        let answered = code.clone().answered_in_words("12345").unwrap();
        let pressed = code.answered_by(0);

        assert_eq!(
            answered.said().what(),
            &What::Answer {
                key: QuestionKey::new("code-1").unwrap(),
                answer: "12345".to_owned(),
            }
        );
        assert_eq!(answered.shown_answer(), None);
        assert_eq!(pressed, Err(Unanswerable::InWords));
    }

    #[test]
    fn asked_again_a_question_stands_until_its_answer_is_read_unless_its_words_or_form_changed() {
        let form = Form::Chosen {
            choices: vec!["Let in".to_owned(), "Turn away".to_owned()],
        };
        let open = asked("access-100", form.clone());
        let shopper = ClientId::new("shopper");
        let key = QuestionKey::new("access-100").unwrap();
        let same = Question::new(shopper.clone(), key.clone(), open.text(), form.clone());
        let reworded = Question::new(shopper.clone(), key.clone(), "John Doe asks again", form);
        let in_words = Question::new(shopper, key, open.text(), Form::Written { secret: false });

        let answered = open.clone().answered_by(0).unwrap();
        let spent = answered.question();

        assert_eq!(open.asked_again(&same, None), AskedAgain::Stands);
        assert_eq!(open.asked_again(&in_words, None), AskedAgain::InAnotherForm);
        assert_eq!(
            spent.asked_again(&reworded, Some(answered.said())),
            AskedAgain::Stands
        );

        let anew = [
            open.asked_again(&reworded, None),
            spent.asked_again(&same, None),
        ];
        let anew = anew.map(|again| match again {
            AskedAgain::Anew(question) => (
                question.text().to_owned(),
                question.shown(),
                question.state(),
                question.version(),
            ),
            AskedAgain::Stands | AskedAgain::InAnotherForm => unreachable!("asked anew"),
        });
        assert_eq!(
            anew,
            [
                (
                    "John Doe asks again".to_owned(),
                    None,
                    QuestionState::Open,
                    3
                ),
                (
                    "John Doe asks to use the shopper".to_owned(),
                    None,
                    QuestionState::Open,
                    4
                ),
            ]
        );
    }

    #[test]
    fn a_choice_fits_a_buttons_data_and_reads_back_from_it() {
        let question = asked(
            "access-100",
            Form::Chosen {
                choices: vec!["Let in".to_owned()],
            },
        );
        let choice = Choice::new(question.id(), 1);

        assert!(choice.data().len() <= 64);
        assert_eq!(Choice::parsed(&choice.data()), Some(choice));
        assert_eq!(Choice::parsed("a/not-an-id/1"), None);
    }
}
