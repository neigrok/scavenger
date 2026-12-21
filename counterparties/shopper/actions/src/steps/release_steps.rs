use shopper_domain::batch::{Batch, Write};
use shopper_domain::step::StepState;

use crate::repositories::{Batches, CommitError, StepRepository, StoreError};

// makes due again what was underway when the shopper stopped: one process works its steps, so at its start no one does
pub struct ReleaseSteps<'a> {
    steps: &'a dyn StepRepository,
    batches: &'a dyn Batches,
}

impl<'a> ReleaseSteps<'a> {
    pub fn new(steps: &'a dyn StepRepository, batches: &'a dyn Batches) -> Self {
        Self { steps, batches }
    }

    pub async fn run(&self) -> Result<usize, StoreError> {
        let steps = self.steps.open().await?;
        let underway = steps.into_iter().filter(|step| step.state() == StepState::Underway);

        let mut batch = Batch::new();
        for step in underway {
            batch.write(Write::ChangedStep(step.released()));
        }

        match self.batches.commit(&batch).await {
            Ok(()) => Ok(batch.writes().len()),
            Err(CommitError::Store(error)) => Err(error),
            Err(
                CommitError::OutdatedPerson(_)
                | CommitError::OutdatedSession(_)
                | CommitError::OutdatedTask(_)
                | CommitError::OutdatedSearch(_),
            ) => {
                unreachable!("a batch of errands and steps holds no person or session")
            }
            Err(error @ (CommitError::OutdatedErrand(_) | CommitError::OutdatedStep(_))) => Err(
                StoreError::new("release the steps underway", &error.to_string()),
            ),
        }
    }
}
