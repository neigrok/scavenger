use maintenance_domain::ids::{ClientId, PressToken};
use maintenance_domain::question::Choice;

use crate::chat::{HearError, OperatorChat};
use crate::repositories::{Batches, CommitError, QuestionRepository};

// what came of a press
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PressHeard {
    Answered { asker: ClientId },
    // a press its question can't take, as one answered already; the operator was told why
    Refused,
    // a button that names no question kept
    Unknown,
}

// a press of a question's button answers it with the choice's words, once
pub struct HearPress<'a> {
    questions: &'a dyn QuestionRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn OperatorChat,
}

impl<'a> HearPress<'a> {
    pub fn new(
        questions: &'a dyn QuestionRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn OperatorChat,
    ) -> Self {
        Self {
            questions,
            batches,
            chat,
        }
    }

    pub async fn run(
        &self,
        press: &PressToken,
        choice: Option<Choice>,
    ) -> Result<PressHeard, HearError> {
        let Some(choice) = choice else {
            self.chat.acknowledge(press, Some("This button belongs to nothing I know.")).await?;

            return Ok(PressHeard::Unknown);
        };

        loop {
            let Some(question) = self.questions.find(choice.question()).await? else {
                self.chat.acknowledge(press, Some("This question is no longer kept.")).await?;

                return Ok(PressHeard::Unknown);
            };

            let answered = match question.answered_by(choice.index()) {
                Ok(answered) => answered,
                Err(unanswerable) => {
                    let notice = format!("This question can't take that: {unanswerable}.");
                    self.chat.acknowledge(press, Some(&notice)).await?;

                    return Ok(PressHeard::Refused);
                }
            };

            match self.batches.commit(&answered.batch()).await {
                Ok(()) => {}
                // pressed twice at once: read again, and the second finds it answered
                Err(CommitError::OutdatedQuestion(_)) => continue,
                Err(CommitError::Store(error)) => return Err(error.into()),
            }

            self.chat.settle(answered.question(), answered.shown_answer()).await?;
            self.chat.acknowledge(press, None).await?;

            return Ok(PressHeard::Answered {
                asker: answered.question().asker().clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use maintenance_domain::ids::QuestionKey;
    use maintenance_domain::question::{Form, Question};
    use maintenance_domain::said::What;

    use super::*;
    use crate::questions::ask::{Ask, AskError};
    use crate::repositories::{Page, SaidRepository};
    use crate::testing::{FakeChat, MemoryStore};

    #[tokio::test]
    async fn a_question_asked_twice_is_shown_once_and_its_first_press_is_its_answer() {
        let store = MemoryStore::default();
        let chat = FakeChat::default();
        let shopper = ClientId::new("shopper");
        let access = Question::new(
            shopper.clone(),
            QuestionKey::new("access-100").unwrap(),
            "John Doe asks to use the shopper",
            Form::Chosen {
                choices: vec!["Let in".to_owned(), "Turn away".to_owned()],
            },
        );
        let in_another_form = Question::new(
            shopper.clone(),
            QuestionKey::new("access-100").unwrap(),
            "John Doe asks to use the shopper",
            Form::Written { secret: false },
        );

        let ask = Ask::new(&store, &store, &store, &chat);
        let asked = ask.run(access.clone()).await.unwrap();
        let asked_again = ask.run(access).await.unwrap();
        let otherwise = ask.run(in_another_form).await;

        let hear = HearPress::new(&store, &store, &chat);
        let turned_away =
            hear.run(&PressToken::new("press-1"), Some(asked.buttons()[1].1)).await.unwrap();
        let let_in =
            hear.run(&PressToken::new("press-2"), Some(asked.buttons()[0].1)).await.unwrap();
        let unknown = hear.run(&PressToken::new("press-3"), None).await.unwrap();

        let said = store.waiting(&shopper, Page::new(0, 10)).await.unwrap();
        let said = said.iter().map(|said| said.what().clone()).collect::<Vec<_>>();

        assert_eq!(asked_again, asked);
        assert_eq!(
            otherwise,
            Err(AskError::AskedInAnotherForm {
                key: QuestionKey::new("access-100").unwrap(),
            })
        );
        assert_eq!(
            *chat.shown.lock().unwrap(),
            ["John Doe asks to use the shopper"]
        );
        assert_eq!(turned_away, PressHeard::Answered { asker: shopper });
        assert_eq!(let_in, PressHeard::Refused);
        assert_eq!(unknown, PressHeard::Unknown);
        assert_eq!(
            said,
            [What::Answer {
                key: QuestionKey::new("access-100").unwrap(),
                answer: "Turn away".to_owned(),
            }]
        );
        assert_eq!(
            *chat.settled.lock().unwrap(),
            [(
                "John Doe asks to use the shopper".to_owned(),
                Some("Turn away".to_owned())
            )]
        );
        assert_eq!(
            *chat.acknowledged.lock().unwrap(),
            [
                ("press-1".to_owned(), None),
                (
                    "press-2".to_owned(),
                    Some("This question can't take that: it is answered already.".to_owned())
                ),
                (
                    "press-3".to_owned(),
                    Some("This button belongs to nothing I know.".to_owned())
                ),
            ]
        );
    }
}
