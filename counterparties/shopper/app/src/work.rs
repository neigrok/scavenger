use std::time::Duration;

use operator::Operator;
use shopper_actions::repositories::{Batches, ErrandRepository, StepRepository};
use shopper_actions::steps::claim_step::{Claim, ClaimStep};
use shopper_actions::steps::finish_step::FinishStep;
use shopper_actions::workers::work::Worker;
use shopper_domain::step::{Lane, StepState, Trouble};
use tokio::time::Instant;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;
use crate::timing::Bell;

// past this a step is given up and tried again later; a stop waits for it
const MOST_TIME: Duration = Duration::from_secs(120);

// works the steps of one lane: each run of it is one worker, and as many run as may work there side by side
pub struct Working<'a> {
    lane: Lane,
    claim_step: ClaimStep<'a>,
    worker: &'a Worker<'a>,
    finish_step: FinishStep<'a>,
    bell: &'a Bell<'a>,
    alarm: Alarm<'a>,
}

impl<'a> Working<'a> {
    pub fn new(
        lane: Lane,
        steps: &'a dyn StepRepository,
        errands: &'a dyn ErrandRepository,
        batches: &'a dyn Batches,
        worker: &'a Worker<'a>,
        bell: &'a Bell<'a>,
        operator: Option<&'a dyn Operator>,
    ) -> Self {
        Self {
            lane,
            claim_step: ClaimStep::new(steps, errands, batches),
            worker,
            finish_step: FinishStep::new(errands, batches),
            bell,
            alarm: Alarm::new(operator),
        }
    }

    // a stop lets the step underway finish, and starts no other
    pub async fn run(&self) -> Result<(), Error> {
        let mut listener = self.bell.listener();

        while !self.bell.is_stopping() {
            listener.listen_anew();

            let (step, errand) = match self.claim_step.run(self.lane, self.bell.now()).await? {
                Claim::Claimed { step, errand } => (step, errand),
                Claim::Nothing { next_at } => {
                    listener.ring_or(next_at).await;
                    continue;
                }
            };

            let started = Instant::now();
            let work = step.work().name();
            let working = self.worker.run(step.work(), &errand, self.bell.now());
            let brought = tokio::time::timeout(MOST_TIME, working);
            let brought = brought.await.unwrap_or_else(|_| {
                Err(Trouble::Passing {
                    reason: format!("it ran past its {} s", MOST_TIME.as_secs()),
                    wait: None,
                })
            });

            let step = self.finish_step.run(step, brought, self.bell.now()).await?;
            let took = started.elapsed().as_millis() as u64;
            let errand = errand.id();
            let trouble = step.trouble().unwrap_or_default();
            match step.state() {
                StepState::Done => {
                    info!(%errand, work, took, "a step is done");
                    self.alarm.clear();
                }
                StepState::Due => {
                    warn!(%errand, work, took, tries = step.tries(), trouble, "a step is tried again later");
                }
                StepState::Failed => {
                    warn!(%errand, work, took, tries = step.tries(), trouble, "a step failed for good");
                    let told =
                        format!("The shopper gave up on a step of an errand ({work}): {trouble}");
                    self.alarm.raise(&told).await;
                }
                StepState::Underway => unreachable!("a step that was finished is underway"),
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
    use counterparty::placing::ids::{ClientId, OrderId};
    use counterparty::placing::log::EventKind;
    use counterparty::placing::port::{Broker, Connection};
    use counterparty::placing::testing::{FakeBroker, FakeFinding};
    use futures_util::FutureExt;
    use futures_util::future::{BoxFuture, join_all};
    use operator::testing::FakeOperator;
    use shopper_actions::errands::paint_errands::PaintErrands;
    use shopper_actions::errands::start_errand::StartErrand;
    use shopper_actions::errands::stop_errand::StopErrand;
    use shopper_actions::errands::wake_errands::WakeErrands;
    use shopper_actions::log::follow_log::FollowLog;
    use shopper_actions::repositories::CursorRepository;
    use shopper_actions::testing::{FakeChat, FakeCursor, FakeErrands, FakeModels, errand};
    use shopper_domain::people::Person;
    use time::OffsetDateTime;
    use time::macros::datetime;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::follow::follow;
    use crate::paint::paint;
    use crate::timing::{Clock, RingingBatches};
    use crate::wake::wake;

    // the time as tokio has it, which passes at once while nothing happens
    struct PausedClock {
        since: Instant,
    }

    impl Clock for PausedClock {
        fn now(&self) -> OffsetDateTime {
            datetime!(2026-01-01 10:00 UTC) + self.since.elapsed()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_loops_work_errands_side_by_side_show_how_each_goes_and_end_at_a_stop() {
        let big_shop = ClientId::new("big-shop".to_owned());
        let shop = Counterparty::new(
            big_shop.clone(),
            "Big shop".to_owned(),
            None,
            datetime!(2026-01-01 9:00 UTC),
            CounterpartyState::Registered,
        );
        let shopper = ClientId::new("shopper".to_owned());
        let connection = Connection::new("http://broker.test/".parse().unwrap(), shopper);
        let broker = FakeBroker::new(connection, vec![(shop, None)]);
        let kept = FakeErrands::new();
        let models = FakeModels::new();
        let chat = FakeChat::new();
        let cursor = FakeCursor::new();
        let operator = FakeOperator::default();
        cursor.put(&broker.log_end().await.unwrap()).await.unwrap();

        let clock = PausedClock {
            since: Instant::now(),
        };
        let stopping = CancellationToken::new();
        let bell = Bell::new(&clock, &stopping);
        let batches = RingingBatches::new(&kept, &bell);
        let follow_log = FollowLog::new(&broker, &cursor, &kept, &kept, &batches);
        let wake_errands = WakeErrands::new(&kept, &batches);
        let paint_errands = PaintErrands::new(&kept, &kept, &chat);
        let worker = Worker::new(&broker, &kept, &models, &models, &models, &chat);
        let lanes = [Lane::Broker, Lane::Models, Lane::Chat].map(|lane| {
            Working::new(
                lane,
                &kept,
                &kept,
                &batches,
                &worker,
                &bell,
                Some(&operator),
            )
        });

        let sofa = errand(100, 1, &["grey sofa"]);
        let bike = errand(100, 2, &["bike"]);
        let john = Person::new("John Doe", sofa.person());
        let mut loops: Vec<BoxFuture<'_, Result<(), Error>>> = vec![
            follow(&follow_log, &bell, Some(&operator)).boxed(),
            wake(&wake_errands, &bell).boxed(),
            paint(&john, &paint_errands, &bell).boxed(),
        ];
        for working in &lanes {
            loops.push(working.run().boxed());
            loops.push(working.run().boxed());
        }

        let happening = async {
            let start_errand = StartErrand::new(&kept, &batches);
            for errand in [&sofa, &bike] {
                let goal = errand.goal().clone();
                start_errand.run(john.telegram(), errand.id(), goal, bell.now()).await.unwrap();
            }
            tokio::time::sleep(Duration::from_secs(5)).await;

            let order = OrderId::new(sofa.id().order(&sofa.goal().wants()[0]).uuid());
            let grey_sofa = FakeFinding::new("big-shop", order, 1, "Grey sofa")
                .with_reference("1")
                .with_file("record.json", "record", "Three seats");
            broker.post(&grey_sofa).await;
            let looked = EventKind::OfferLooked {
                order,
                counterparty: big_shop.clone(),
                missed: None,
            };
            broker.happen(looked).await;

            let stop_errand = StopErrand::new(&kept, &batches);
            stop_errand.run(john.telegram(), bike.id(), bell.now()).await.unwrap();
            tokio::time::sleep(Duration::from_secs(60)).await;
            stopping.cancel();
        };
        let (ended, ()) = tokio::join!(join_all(loops), happening);

        assert!(ended.into_iter().all(|ended| ended.is_ok()));
        assert_eq!(
            broker.asked().await,
            [
                r#"publish {"want":"grey sofa"}"#,
                r#"publish {"want":"bike"}"#,
                r#"cancel {"want":"bike"}"#,
                r#"cancel {"want":"grey sofa"}"#,
            ]
        );
        assert_eq!(
            chat.done().await,
            [
                "to 100: grey sofa, Searching, 0 found",
                "to 100: bike, Searching, 0 found",
                "501 now: grey sofa, Searching, 0 found",
                "502 now: bike, Stopped, 0 found",
                "501 now: grey sofa, Choosing, 1 found",
                "to 100: grey sofa ends in Grey sofa (no photo)",
                "501 now: grey sofa, Picked(1), 1 found",
            ]
        );
        assert_eq!(clock.since.elapsed(), Duration::from_secs(65));
        assert_eq!(*operator.told.lock().await, Vec::<String>::new());
    }
}
