use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::fact::Fact;
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, ErrandRepository, StoreError};

// tells an errand what happened, and keeps what it makes of it with the steps it needs next; when another fact got in
// first, the errand is read and told again
pub struct TakeFact<'a> {
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> TakeFact<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self { errands, batches }
    }

    pub async fn run(
        &self,
        id: ErrandId,
        fact: &Fact,
        now: OffsetDateTime,
    ) -> Result<Option<Errand>, StoreError> {
        loop {
            let Some(errand) = self.errands.find(id).await? else {
                return Ok(None);
            };

            let (errand, batch) = errand.told(fact, now).into_parts();
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(Some(errand)),
                Err(CommitError::OutdatedErrand(_) | CommitError::OutdatedStep(_)) => continue,
                Err(CommitError::Store(error)) => return Err(error),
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
