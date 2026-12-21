use shopper_domain::batch::{Batch, Write};
use shopper_domain::errand::Errand;
use shopper_domain::step::{Lane, Queue, Step};
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, ErrandRepository, StepRepository, StoreError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claim {
    // the step is the claimer's, and the errand as it is now
    Claimed { step: Step, errand: Box<Errand> },
    // nothing to do now; a step that waits for another try is due then
    Nothing { next_at: Option<OffsetDateTime> },
}

// claims the next step of a lane for one worker; a step its errand no longer needs is dropped instead
pub struct ClaimStep<'a> {
    steps: &'a dyn StepRepository,
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> ClaimStep<'a> {
    pub fn new(
        steps: &'a dyn StepRepository,
        errands: &'a dyn ErrandRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            steps,
            errands,
            batches,
        }
    }

    pub async fn run(&self, lane: Lane, now: OffsetDateTime) -> Result<Claim, StoreError> {
        loop {
            let queue = Queue::new(self.steps.open().await?);
            let Some(step) = queue.next(lane, now) else {
                let next_at = queue.next_at(lane);
                return Ok(Claim::Nothing { next_at });
            };

            let errand = self.errands.find(step.errand()).await?;
            let needing = errand.filter(|errand| errand.needs().contains(&step.work()));
            let claimed = step.clone().claimed(now);

            let mut batch = Batch::new();
            batch.write(match needing {
                Some(_) => Write::ChangedStep(claimed.clone()),
                None => Write::UnneededStep(step.clone()),
            });
            match (self.batches.commit(&batch).await, needing) {
                (Ok(()), Some(errand)) => {
                    let step = claimed;
                    let errand = Box::new(errand);
                    return Ok(Claim::Claimed { step, errand });
                }
                (Ok(()), None) => {}
                // another worker claimed it first
                (Err(CommitError::OutdatedStep(_) | CommitError::OutdatedErrand(_)), _) => {}
                (Err(CommitError::Store(error)), _) => return Err(error),
                (
                    Err(
                        CommitError::OutdatedPerson(_)
                        | CommitError::OutdatedSession(_)
                        | CommitError::OutdatedTask(_)
                        | CommitError::OutdatedSearch(_),
                    ),
                    _,
                ) => {
                    unreachable!("a batch of errands and steps holds no person or session")
                }
            }
        }
    }
}
