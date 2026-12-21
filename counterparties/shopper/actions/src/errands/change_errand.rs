use shopper_domain::errand::{ChangeError, Errand, ErrandId};
use shopper_domain::goal::GoalChange;
use shopper_domain::people::TelegramId;
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, ErrandRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum ChangeErrandError {
    #[error("they have no errand {0}")]
    Unknown(ErrandId),
    #[error(transparent)]
    Change(#[from] ChangeError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// changes what a person's errand is after, and has it go on from there
pub struct ChangeErrand<'a> {
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> ChangeErrand<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self { errands, batches }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: ErrandId,
        change: &GoalChange,
        now: OffsetDateTime,
    ) -> Result<Errand, ChangeErrandError> {
        loop {
            let errand = self.errands.find(id).await?;
            let Some(errand) = errand.filter(|errand| errand.person() == person) else {
                return Err(ChangeErrandError::Unknown(id));
            };

            let (errand, batch) = errand.changed(change, now)?.into_parts();
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(errand),
                Err(CommitError::OutdatedErrand(_) | CommitError::OutdatedStep(_)) => continue,
                Err(CommitError::Store(error)) => return Err(error.into()),
                Err(
                    CommitError::OutdatedPerson(_)
                    | CommitError::OutdatedSession(_)
                    | CommitError::OutdatedTask(_)
                    | CommitError::OutdatedSearch(_),
                ) => {
                    unreachable!("a batch of errands and steps holds no person or session")
                }
            }
        }
    }
}
