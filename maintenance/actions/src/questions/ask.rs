use maintenance_domain::batch::{Batch, Write};
use maintenance_domain::ids::QuestionKey;
use maintenance_domain::question::Question;

use crate::chat::{ChatError, OperatorChat};
use crate::repositories::{Batches, CommitError, QuestionRepository, StoreError};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AskError {
    #[error("question {key} was asked before in other words or another form")]
    AskedOtherwise { key: QuestionKey },
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// a client's question, kept and shown in the operator's chat once, however often it is asked
pub struct Ask<'a> {
    questions: &'a dyn QuestionRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn OperatorChat,
}

impl<'a> Ask<'a> {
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

    // the question as it is kept: asked before, as it was then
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
            if !kept.asks_as(&question) {
                return Err(AskError::AskedOtherwise {
                    key: question.key().clone(),
                });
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
