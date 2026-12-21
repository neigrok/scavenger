use shopper_domain::answer::Answer;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::session::Session;

use crate::repositories::{Batches, CommitError, StoreError};

// releases a session to idle, with the answer its turn produced kept in the same transaction
pub struct ReleaseSessions<'a> {
    batches: &'a dyn Batches,
}

impl<'a> ReleaseSessions<'a> {
    pub fn new(batches: &'a dyn Batches) -> Self {
        Self { batches }
    }

    pub async fn run(
        &self,
        session: Session,
        answer: Option<&Answer>,
    ) -> Result<Option<Session>, StoreError> {
        let released = session
            .finish()
            .map_err(|error| StoreError::new("release a session", &error.to_string()))?;

        let mut batch = Batch::new();
        if let Some(answer) = answer {
            batch.write(Write::Answer(answer.clone()));
        }
        batch.write(Write::ChangedSession(released.clone()));

        match self.batches.commit(&batch).await {
            Ok(()) => Ok(Some(released)),
            Err(CommitError::OutdatedSession(_)) => Ok(None),
            Err(error) => Err(StoreError::new("release a session", &error.to_string())),
        }
    }
}
