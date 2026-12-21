use shopper_domain::batch::{Batch, Write};
use shopper_domain::fact::Fact;
use shopper_domain::step::{Step, StepState, Trouble};
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, ErrandRepository, StoreError};

// keeps how a claimed step went, together with what its errand makes of what it brought
pub struct FinishStep<'a> {
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> FinishStep<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self { errands, batches }
    }

    // a step in trouble is due again after a while; one that failed for good is a fact too
    pub async fn run(
        &self,
        step: Step,
        brought: Result<Fact, Trouble>,
        now: OffsetDateTime,
    ) -> Result<Step, StoreError> {
        let (step, fact) = match brought {
            Ok(fact) => (step.done(), Some(fact)),
            Err(trouble) => {
                let step = step.troubled(&trouble, now);
                let failed = (step.state() == StepState::Failed).then(|| Fact::Failed(step.work()));

                (step, failed)
            }
        };

        loop {
            let errand = self.errands.find(step.errand()).await?;

            let mut batch = match (errand, &fact) {
                (Some(errand), Some(fact)) => errand.told(fact, now).into_parts().1,
                (None, _) | (_, None) => Batch::new(),
            };
            batch.write(Write::ChangedStep(step.clone()));

            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(step),
                // another fact got in first: the errand is read and told again, and no one is asked twice
                Err(CommitError::OutdatedErrand(_)) => continue,
                Err(error @ CommitError::OutdatedStep(_)) => {
                    return Err(StoreError::new("finish a step", &error.to_string()));
                }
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

#[cfg(test)]
mod tests {
    use shopper_domain::errand::Errand;
    use shopper_domain::search::CounterpartyId;
    use shopper_domain::step::{Lane, Work};
    use time::Duration;

    use super::*;
    use crate::steps::claim_step::{Claim, ClaimStep};
    use crate::testing::{FakeErrands, errand};

    async fn started(errands: &FakeErrands) -> Errand {
        let (errand, batch) = errand(100, 1, &["grey sofa"]).started().into_parts();
        errands.commit(&batch).await.unwrap();

        errand
    }

    #[tokio::test]
    async fn a_fact_that_gets_in_first_stays_and_what_the_step_brought_is_told_after_it() {
        let errands = FakeErrands::new();
        let errand = started(&errands).await;
        let order = errand.searches()[0].order();
        let now = errand.started_at();

        let claim = ClaimStep::new(&errands, &errands, &errands).run(Lane::Broker, now).await;
        let Claim::Claimed { step, errand } = claim.unwrap() else {
            unreachable!("its order is to be published");
        };
        let refused = Fact::SourceRefused {
            order,
            counterparty: CounterpartyId::new("car-shop"),
            reason: "I only know cars".to_owned(),
        };
        let (errand, ahead) = errand.told(&refused, now).into_parts();
        errands.commit_before_next(ahead).await;

        let asked = Fact::Asked {
            order,
            counterparties: vec![
                (CounterpartyId::new("big-shop"), "Big shop".to_owned()),
                (CounterpartyId::new("car-shop"), "Car shop".to_owned()),
            ],
        };
        FinishStep::new(&errands, &errands).run(step, Ok(asked), now).await.unwrap();

        let kept = ErrandRepository::find(&errands, errand.id()).await.unwrap().unwrap();
        let sources = kept.searches()[0].sources().iter();
        let sources = sources.map(|source| format!("{}: {:?}", source.title(), source.state()));
        assert_eq!(
            sources.collect::<Vec<_>>(),
            [
                r#"Car shop: NotForThis { reason: "I only know cars" }"#,
                "Big shop: Asked",
            ]
        );
    }

    #[tokio::test]
    async fn a_step_of_an_errand_stopped_meanwhile_is_dropped_and_one_underway_is_cleared_up_after()
    {
        let errands = FakeErrands::new();
        let claim_step = ClaimStep::new(&errands, &errands, &errands);
        let finish_step = FinishStep::new(&errands, &errands);
        let sofa = started(&errands).await;
        let order = sofa.searches()[0].order();
        let now = sofa.started_at();

        let (bike, batch) = errand(100, 2, &["bike"]).started().into_parts();
        errands.commit(&batch).await.unwrap();
        let Claim::Claimed { step, errand } = claim_step.run(Lane::Broker, now).await.unwrap()
        else {
            unreachable!("two orders are to be published");
        };
        for errand in [&errand, &bike] {
            let stopped = errand.clone().told(&Fact::Stopped, now);
            errands.commit(stopped.batch()).await.unwrap();
        }

        // the bike's order was never published, and the sofa's was, so it is to be cancelled
        let nothing = claim_step.run(Lane::Broker, now).await.unwrap();
        let counterparties = Vec::new();
        finish_step
            .run(
                step,
                Ok(Fact::Asked {
                    order,
                    counterparties,
                }),
                now,
            )
            .await
            .unwrap();

        let kept = errands.steps().await;
        let kept = kept.iter().map(|step| (step.work(), step.state())).collect::<Vec<_>>();
        assert_eq!(nothing, Claim::Nothing { next_at: None });
        assert_eq!(
            kept,
            [
                (Work::Ask(order), StepState::Done),
                (Work::Cancel(order), StepState::Due),
            ]
        );
    }

    #[tokio::test]
    async fn a_step_that_fails_for_good_ends_its_errand_in_saying_so() {
        let errands = FakeErrands::new();
        let claim_step = ClaimStep::new(&errands, &errands, &errands);
        let finish_step = FinishStep::new(&errands, &errands);
        let mut now = started(&errands).await.started_at();

        let mut states = Vec::new();
        for _ in 0..4 {
            let Claim::Claimed { step, .. } = claim_step.run(Lane::Broker, now).await.unwrap()
            else {
                unreachable!("the order is tried again");
            };
            let away = Trouble::Passing {
                reason: "the broker is away".to_owned(),
                wait: None,
            };
            let step = finish_step.run(step, Err(away), now).await.unwrap();

            states.push(step.state());
            now += Duration::seconds(30);
        }

        let steps = errands.steps().await;
        let works = steps.iter().map(Step::work).collect::<Vec<_>>();
        assert_eq!(
            states,
            [
                StepState::Due,
                StepState::Due,
                StepState::Due,
                StepState::Failed
            ]
        );
        assert_eq!(
            works[1..],
            [Work::Answer {
                revision: 1,
                round: 0
            }]
        );
    }
}
