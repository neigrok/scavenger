use maintenance_domain::batch::{Batch, Write};
use maintenance_domain::ids::{QuestionKey, SaidId};
use maintenance_domain::question::{AskedAgain, Question};

use crate::chat::{ChatError, OperatorChat};
use crate::repositories::{Batches, CommitError, QuestionRepository, SaidRepository, StoreError};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AskError {
    #[error("question {key} still waits for its answer in the form it was asked in before")]
    AskedInAnotherForm { key: QuestionKey },
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// a client's question, kept and shown in the operator's chat once until the client has read its answer, however often
// it is asked
pub struct Ask<'a> {
    questions: &'a dyn QuestionRepository,
    said: &'a dyn SaidRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn OperatorChat,
}

impl<'a> Ask<'a> {
    pub fn new(
        questions: &'a dyn QuestionRepository,
        said: &'a dyn SaidRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn OperatorChat,
    ) -> Self {
        Self {
            questions,
            said,
            batches,
            chat,
        }
    }

    // the question as it is kept: standing from before, as it was then
    pub async fn run(&self, question: Question) -> Result<Question, AskError> {
        let mut asked = Batch::new();
        asked.write(Write::NewQuestion(question.clone()));
        match self.batches.commit(&asked).await {
            Ok(()) => {}
            Err(CommitError::OutdatedQuestion(_)) => {
                unreachable!("a new question is kept or left as it was")
            }
            Err(CommitError::Store(error)) => return Err(error.into()),
        }

        loop {
            let Some(kept) = self.questions.find(question.id()).await? else {
                return Err(StoreError::new("find the question just kept", "it is gone").into());
            };
            let unread_answer = self.said.find(SaidId::answering(kept.id())).await?;

            match kept.asked_again(&question, unread_answer.as_ref()) {
                AskedAgain::Stands => {}
                AskedAgain::Anew(anew) => {
                    let mut asking = Batch::new();
                    asking.write(Write::ChangedQuestion(anew));
                    match self.batches.commit(&asking).await {
                        Ok(()) | Err(CommitError::OutdatedQuestion(_)) => continue,
                        Err(CommitError::Store(error)) => return Err(error.into()),
                    }
                }
                AskedAgain::InAnotherForm => {
                    return Err(AskError::AskedInAnotherForm {
                        key: question.key().clone(),
                    });
                }
            }

            if kept.shown().is_some() {
                return Ok(kept);
            }

            let message = self.chat.show(&kept).await?;
            let shown = kept.shown_as(message);

            let mut showing = Batch::new();
            showing.write(Write::ChangedQuestion(shown.clone()));
            match self.batches.commit(&showing).await {
                Ok(()) => return Ok(shown),
                // the same question, asked at the same time, was shown first: this showing goes
                Err(CommitError::OutdatedQuestion(_)) => self.chat.wipe(message).await?,
                Err(CommitError::Store(error)) => return Err(error.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use maintenance_domain::ids::{ClientId, PressToken};
    use maintenance_domain::question::{Choice, Form, QuestionState};

    use super::*;
    use crate::hearing::hear_press::HearPress;
    use crate::testing::{FakeChat, MemoryStore};

    #[tokio::test]
    async fn a_question_whose_answer_was_read_is_shown_anew_when_asked_again_and_not_a_moment_before()
     {
        let store = MemoryStore::default();
        let chat = FakeChat::default();
        let shopper = ClientId::new("shopper");
        let asking = |text: &str| {
            Question::new(
                shopper.clone(),
                QuestionKey::new("access-100").unwrap(),
                text,
                Form::Chosen {
                    choices: vec!["Let in".to_owned(), "Turn away".to_owned()],
                },
            )
        };

        let ask = Ask::new(&store, &store, &store, &chat);
        let first = ask.run(asking("John Doe wrote: Hello")).await.unwrap();
        let hear = HearPress::new(&store, &store, &chat);
        let let_in = Some(Choice::new(first.id(), 0));
        hear.run(&PressToken::new("press-1"), let_in).await.unwrap();

        let unread = ask.run(asking("John Doe wrote: A red bike")).await.unwrap();
        store.forget(&shopper, SaidId::answering(first.id())).await.unwrap();
        let read = ask.run(asking("John Doe wrote: A red bike")).await.unwrap();
        let reworded = ask.run(asking("John Doe wrote: A grey sofa")).await.unwrap();
        hear.run(&PressToken::new("press-2"), let_in).await.unwrap();

        let answer = SaidRepository::find(&store, SaidId::answering(first.id())).await.unwrap();

        assert_eq!(
            [unread.state(), read.state(), reworded.state()],
            [
                QuestionState::Answered,
                QuestionState::Open,
                QuestionState::Open
            ]
        );
        assert_eq!(
            *chat.shown.lock().unwrap(),
            [
                "John Doe wrote: Hello",
                "John Doe wrote: A red bike",
                "John Doe wrote: A grey sofa"
            ]
        );
        assert!(answer.is_some());
    }
}
