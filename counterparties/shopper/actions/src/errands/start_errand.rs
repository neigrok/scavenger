use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::goal::Goal;
use shopper_domain::people::TelegramId;
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, ErrandRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum StartErrandError {
    #[error(
        "they have {open} errands open, which is the most at once: one has to end or be stopped first"
    )]
    TooMany { open: usize },
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    New(Errand),
    // a turn cut off had started it already
    Before(Errand),
}

// starts an errand, and leaves its first steps for the workers
pub struct StartErrand<'a> {
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> StartErrand<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self { errands, batches }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: ErrandId,
        goal: Goal,
        now: OffsetDateTime,
    ) -> Result<Start, StartErrandError> {
        // what is watched has its answer, and waits for nothing
        let open = self.errands.open(person).await?;
        let others = open.iter().filter(|errand| errand.is_open() && errand.id() != id).count();
        if others >= Errand::MOST_OPEN {
            return Err(StartErrandError::TooMany { open: others });
        }

        let (errand, batch) = Errand::new(id, person, goal, now).started().into_parts();
        match self.batches.commit(&batch).await {
            Ok(()) => Ok(Start::New(errand)),
            Err(CommitError::OutdatedErrand(_) | CommitError::OutdatedStep(_)) => {
                let Some(before) = self.errands.find(id).await? else {
                    return Err(StartErrandError::Store(StoreError::new(
                        "start an errand",
                        &format!("errand {id} is there and can't be found"),
                    )));
                };

                Ok(Start::Before(before))
            }
            Err(CommitError::Store(error)) => Err(error.into()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errands::stop_errand::StopErrand;
    use crate::testing::{FakeErrands, errand};

    #[tokio::test]
    async fn an_errand_starts_once_and_not_beyond_the_most_a_person_has_open() {
        let errands = FakeErrands::new();
        let start_errand = StartErrand::new(&errands, &errands);
        let start = async |nth: u32| {
            let sofa = errand(100, nth, &["sofa"]);
            let goal = sofa.goal().clone();
            let started = start_errand.run(sofa.person(), sofa.id(), goal, sofa.started_at()).await;

            match started {
                Ok(Start::New(_)) => "started".to_owned(),
                Ok(Start::Before(_)) => "started before".to_owned(),
                Err(error) => error.to_string(),
            }
        };

        let mut starts = Vec::new();
        for nth in [1, 2, 3, 4, 5, 5, 6] {
            starts.push(start(nth).await);
        }
        let first = errand(100, 1, &["sofa"]);
        StopErrand::new(&errands, &errands)
            .run(first.person(), first.id(), first.started_at())
            .await
            .unwrap();
        starts.push(start(6).await);

        assert_eq!(
            starts,
            [
                "started",
                "started",
                "started",
                "started",
                "started",
                "started before",
                "they have 5 errands open, which is the most at once: one has to end or be stopped first",
                "started",
            ]
        );
    }
}
