use async_trait::async_trait;
use shopper_actions::repositories::{Batches, CommitError, StoreError};
use shopper_domain::batch::{Batch, Write};
use sqlx::SqlitePool;

use crate::answers::AnswerStore;
use crate::candidates::CandidateTable;
use crate::entries::EntryStore;
use crate::errands::ErrandStore;
use crate::facts::FactStore;
use crate::listings::ListingStore;
use crate::markets::MarketStore;
use crate::notices::NoticeStore;
use crate::people::PersonStore;
use crate::sessions::SessionStore;
use crate::showings::ShowingStore;
use crate::steps::StepStore;
use crate::task_reports::TaskReportStore;
use crate::task_searches::TaskSearchStore;
use crate::tasks::TaskStore;

// writes a batch to the tables it touches, in one transaction
pub struct BatchStore {
    pool: SqlitePool,
}

impl BatchStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Batches for BatchStore {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        if batch.writes().is_empty() {
            return Ok(());
        }

        let failed = |error: sqlx::Error| StoreError::new("keep a batch", &error.to_string());
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(failed)?;

        for write in batch.writes() {
            match write {
                Write::NewErrand(errand) => ErrandStore::insert(&mut transaction, errand).await?,
                Write::ChangedErrand(errand) => {
                    ErrandStore::replace(&mut transaction, errand).await?;
                }
                Write::Candidate { errand, candidate } => {
                    CandidateTable::put(&mut transaction, *errand, candidate).await?;
                }
                Write::NeededStep(step) => StepStore::insert(&mut transaction, step).await?,
                Write::ChangedStep(step) => StepStore::replace(&mut transaction, step).await?,
                Write::UnneededStep(step) => StepStore::delete(&mut transaction, step).await?,
                Write::Showing(showing) => ShowingStore::insert(&mut transaction, showing).await?,
                Write::Market(market) => MarketStore::put(&mut transaction, market).await?,
                Write::NewPerson(person) => PersonStore::insert(&mut transaction, person).await?,
                Write::ChangedPerson(person) => {
                    PersonStore::replace(&mut transaction, person).await?
                }
                Write::NewSession(session) => {
                    SessionStore::insert(&mut transaction, session).await?
                }
                Write::ChangedSession(session) => {
                    SessionStore::replace(&mut transaction, session).await?;
                }
                Write::Entry(entry) => EntryStore::insert(&mut transaction, entry).await?,
                Write::Answer(answer) => AnswerStore::insert(&mut transaction, answer).await?,
                Write::Notice(notice) => NoticeStore::insert(&mut transaction, notice).await?,
                Write::TakenNotice(notice) => NoticeStore::take(&mut transaction, notice).await?,
                Write::RememberedFact(fact) => {
                    FactStore::remember(&mut transaction, fact).await?;
                }
                Write::ForgottenFact { person, text } => {
                    FactStore::forget(&mut transaction, *person, text).await?;
                }
                Write::NewTask(task) => TaskStore::insert(&mut transaction, task).await?,
                Write::ChangedTask(task) => TaskStore::replace(&mut transaction, task).await?,
                Write::NewSearch(search) => {
                    TaskSearchStore::insert(&mut transaction, search).await?
                }
                Write::ChangedSearch(search) => {
                    TaskSearchStore::replace(&mut transaction, search).await?;
                }
                Write::Listing(listing) => ListingStore::insert(&mut transaction, listing).await?,
                Write::TaskReport(report) => {
                    TaskReportStore::insert(&mut transaction, report).await?
                }
            }
        }

        transaction.commit().await.map_err(failed)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::{
        ErrandRepository, LiveMessageRepository, MarketRepository, ShowingRepository,
        StepRepository,
    };
    use shopper_actions::testing::errand;
    use shopper_domain::candidate::{CandidateNumber, Find, FindingPlace, ItemId, Mark};
    use shopper_domain::errand::{Errand, Stage};
    use shopper_domain::fact::Fact;
    use shopper_domain::goal::{
        Goal, GoalChange, NewInquiry, NewWant, Terms, WantChange, WantNumber,
    };
    use shopper_domain::market::{Market, Segment};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::needs::{Judged, Meets, Need, Weight};
    use shopper_domain::people::TelegramId;
    use shopper_domain::picks::{Fit, Glance, PassedOver, Pick, Picks, Warning};
    use shopper_domain::report::{Answered, Claim, Report};
    use shopper_domain::research::{Assessment, Conclusion, GuideLine};
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::showing::{LiveMessage, Showing};
    use shopper_domain::step::{Step, StepState, Trouble};
    use time::Duration;

    use super::*;
    use crate::Database;

    fn found(order: OrderId, slot: u64) -> Fact {
        let shop = CounterpartyId::new("big-shop");
        let place = FindingPlace::new(order, slot);
        let item = ItemId::found(&shop, None, place);
        let url = format!("https://shop.test/{slot}");

        Fact::Found(Find::new(
            item,
            shop,
            place,
            &format!("Sofa {slot}"),
            Some(&url),
        ))
    }

    #[tokio::test]
    async fn an_errand_is_read_back_at_every_stage_as_it_was_kept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path).await.unwrap();
        let errands = database.errands();
        let batches = database.batches();

        let (sofa, batch) = errand(100, 1, &["grey sofa", "blue sofa"]).started().into_parts();
        batches.commit(&batch).await.unwrap();
        let now = sofa.started_at();
        let grey = sofa.searches()[0].order();
        let blue = sofa.searches()[1].order();
        let john = sofa.person();
        let message = |number| MessageId::new(TelegramId::new(1), john, MessageNumber::new(number));

        let sofas = Segment::new(r#"{"want":"sofa","location":"Dubai"}"#);
        let checks = GoalChange {
            changed: vec![WantChange {
                number: WantNumber::new(1),
                name: None,
                terms: None,
                segment: Some(sofas.clone()),
            }],
            needs: Some(vec![
                Need::new("No sharp edges", Weight::Safety, "a toddler at home"),
                Need::new("Fits a wall of 2 m", Weight::Must, "the wall is 2 m"),
                Need::new("Washable cover", Weight::Nice, ""),
            ]),
            notes: Some("No leather".to_owned()),
            inquiries_added: ["Grey sofa", "Blue sofa"]
                .map(|about| NewInquiry::new(about, &["What breaks?".to_owned()]))
                .to_vec(),
            ..GoalChange::default()
        };
        let (sofa, batch) = sofa.changed(&checks, now).unwrap().into_parts();
        let [grey_report, blue_report] =
            [0, 1].map(|nth: usize| sofa.id().report_order(&sofa.goal().inquiries()[nth]));
        let market = sofa.id().market_order(sofas.id());
        let told = |slot: u64, told_at| Fact::MarketTold {
            counterparty: CounterpartyId::new("big-shop"),
            title: format!("Market: sofas in Dubai, {slot}0 listings"),
            place: FindingPlace::new(market, slot),
            told_at,
        };
        batches.commit(&batch).await.unwrap();
        let mut read = vec![errands.find(sofa.id()).await.unwrap()];
        let mut kept = vec![Some(sofa.clone())];

        let counterparties = vec![(CounterpartyId::new("big-shop"), "Big shop".to_owned())];
        let first = CandidateNumber::new(1);
        let recall = Claim::new(
            "100 were recalled.",
            "A recall",
            Some("Jan 2026"),
            "https://example.com/recalls/1",
        );
        let legs = Answered::new("What breaks?", Some("The legs."), vec![recall.clone()]);
        let report = Report::new("Grey sofa", vec![legs]);
        let warnings = vec![Warning::new("Look at the legs.", recall.clone())];
        let pick = Pick::new(first, "Grey sofa", "It fits the wall")
            .with_price(Some("900 AED"))
            .with_market(Some("300 AED under 3 like ones"))
            .with_speaks_against(Some("No photos of the back"))
            .with_judged(vec![
                Judged::new(&sofa.goal().needs()[0], Meets::Yes, "round corners")
                    .with_source(Some(recall.clone())),
                Judged::new(&sofa.goal().needs()[1], Meets::Partly, "2 m to the last cm"),
                Judged::new(&sofa.goal().needs()[2], Meets::Unknown, ""),
            ]);
        let sold = || vec![PassedOver::new("Sold", vec![CandidateNumber::new(2)])];
        let facts = [
            vec![
                Fact::Asked {
                    order: grey,
                    counterparties,
                },
                Fact::SourceLooking {
                    order: blue,
                    counterparty: CounterpartyId::new("small-shop"),
                },
                Fact::SourceRefused {
                    order: blue,
                    counterparty: CounterpartyId::new("car-shop"),
                    reason: "I only know cars".to_owned(),
                },
                Fact::SourceFailing {
                    order: blue,
                    counterparty: CounterpartyId::new("shut-shop"),
                    reason: "Turned away".to_owned(),
                },
            ],
            (1..=11).map(|slot| found(grey, slot)).collect(),
            vec![
                Fact::Marked {
                    candidate: first,
                    mark: Mark::Liked,
                },
                Fact::Reported {
                    order: grey_report,
                    report,
                },
                // an older market is no news
                told(4, now + Duration::seconds(30)),
                told(2, now),
                Fact::OrderEnded(grey),
                Fact::OrderEnded(blue),
                Fact::OrderEnded(grey_report),
                Fact::OrderEnded(blue_report),
                Fact::OrderEnded(market),
                Fact::Sifted {
                    revision: 2,
                    round: 0,
                    glances: vec![
                        Glance::new(first, Fit::new(8), "Fits"),
                        Glance::new(CandidateNumber::new(2), Fit::new(0), "Sold"),
                    ],
                },
                Fact::Compared {
                    revision: 2,
                    round: 0,
                    picks: Picks::new("Take it", vec![pick], sold()).with_warnings(warnings),
                },
                Fact::Answered {
                    revision: 2,
                    round: 0,
                    showings: vec![
                        Showing::new(message(501), sofa.id(), vec![first]),
                        Showing::new(message(502), sofa.id(), vec![first]),
                    ],
                },
            ],
        ]
        .concat();

        let mut sofa = sofa;
        for fact in &facts {
            let (told, batch) = sofa.told(fact, now + Duration::seconds(9)).into_parts();
            sofa = told;
            batches.commit(&batch).await.unwrap();
            read.push(errands.find(sofa.id()).await.unwrap());
            kept.push(Some(sofa.clone()));
        }

        // watched, it finds a new sofa, and a round looks at it beside the picks
        let watching = sofa.id().watch_order(&sofa.goal().wants()[0], 1);
        let watched = [
            (
                Fact::Watched {
                    until: now + Duration::days(30),
                },
                now + Duration::minutes(1),
            ),
            (found(watching, 12), now + Duration::minutes(2)),
            (Fact::TimePassed, now + Duration::minutes(8)),
        ];
        for (fact, at) in &watched {
            let (told, batch) = sofa.told(fact, *at).into_parts();
            sofa = told;
            batches.commit(&batch).await.unwrap();
            read.push(errands.find(sofa.id()).await.unwrap());
            kept.push(Some(sofa.clone()));
        }

        let Stage::Sifting(round) = sofa.stage() else {
            panic!("the watch has no round underway");
        };
        assert_eq!(round.number(), 1);
        assert_eq!(round.news(), [CandidateNumber::new(12)]);
        assert_eq!(read, kept);
        assert_eq!(
            database.markets().by_segments(&[sofas.id()]).await.unwrap(),
            [Market::new(
                sofas.id(),
                CounterpartyId::new("big-shop"),
                "Market: sofas in Dubai, 40 listings",
                FindingPlace::new(market, 4),
                now + Duration::seconds(30),
            )]
        );
        assert_eq!(errands.open(john).await.unwrap(), [sofa.clone()]);
        assert_eq!(errands.recent(john, 5).await.unwrap(), [sofa.clone()]);
        assert_eq!(
            database.showings().recent(john, 5).await.unwrap(),
            [
                Showing::new(message(501), sofa.id(), vec![first]),
                Showing::new(message(502), sofa.id(), vec![first]),
            ]
        );
    }

    #[tokio::test]
    async fn an_errand_that_researches_is_read_back_as_it_was_kept_until_it_concluded() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path).await.unwrap();
        let errands = database.errands();
        let batches = database.batches();

        let sofa = errand(100, 1, &["grey sofa"]);
        let goal = Goal::new(
            "A sofa that lasts",
            "A sofa for a family with a big dog",
            &[],
            &[],
            vec![Need::new(
                "No sharp edges",
                Weight::Safety,
                "a toddler at home",
            )],
            "",
        )
        .unwrap();
        let started = Errand::new(sofa.id(), sofa.person(), goal, sofa.started_at());
        let (sofa, batch) = started.started().into_parts();
        batches.commit(&batch).await.unwrap();
        let now = sofa.started_at();

        let sofas = Segment::new(r#"{"want":"sofa","location":"Dubai"}"#);
        let claim = Claim::new(
            "Leather lasts with dogs",
            "Owners",
            None,
            "https://a.test/1",
        );
        let want = NewWant::new("Leather sofa", Terms::new(r#"{"want":"leather sofa"}"#))
            .with_segment(Some(sofas));
        let scratch_proof = Need::new("Scratch-proof", Weight::Must, "a big dog");
        let leather = Assessment::new(
            "Leather sofa",
            vec![
                Judged::new(&scratch_proof, Meets::Partly, "scuffs, but lasts")
                    .with_source(Some(claim.clone())),
            ],
        );
        let conclusion = Conclusion::new(
            vec![GuideLine::new("Leather lasts", vec![claim])],
            vec![want],
            vec![leather],
            vec![scratch_proof],
            "A big dog",
        );
        let research = sofa.id().research_order();
        let researcher = (
            CounterpartyId::new("researcher"),
            "The researcher".to_owned(),
        );
        let facts = [
            (
                Fact::Asked {
                    order: research,
                    counterparties: vec![researcher],
                },
                now,
            ),
            (
                Fact::Researched {
                    order: research,
                    conclusion,
                },
                now + Duration::minutes(10),
            ),
        ];

        let mut sofa = sofa;
        let mut read = vec![errands.find(sofa.id()).await.unwrap()];
        let mut kept = vec![Some(sofa.clone())];
        let mut stages = vec![sofa.stage().clone()];
        let mut works = vec![steps_needed(&database).await];
        for (fact, at) in &facts {
            let (told, batch) = sofa.told(fact, *at).into_parts();
            sofa = told;
            batches.commit(&batch).await.unwrap();
            read.push(errands.find(sofa.id()).await.unwrap());
            kept.push(Some(sofa.clone()));
            stages.push(sofa.stage().clone());
            works.push(steps_needed(&database).await);
        }

        assert_eq!(read, kept);
        assert_eq!(
            stages,
            [
                Stage::Researching,
                Stage::Researching,
                Stage::Searching {
                    wakes_at: now + Duration::minutes(10) + Duration::seconds(40),
                },
            ]
        );
        assert_eq!(
            works,
            [
                vec!["ask"],
                vec!["ask"],
                vec!["ask", "cancel", "ask", "ask"],
            ]
        );
    }

    // the work of every step kept, in the order kept
    async fn steps_needed(database: &Database) -> Vec<&'static str> {
        let steps = database.steps().open().await.unwrap();

        steps.iter().map(|step| step.work().name()).collect()
    }

    #[tokio::test]
    async fn a_batch_made_of_what_has_changed_since_is_refused_whole() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path).await.unwrap();
        let batches = database.batches();
        let steps = database.steps();

        let (sofa, started) = errand(100, 1, &["sofa"]).started().into_parts();
        batches.commit(&started).await.unwrap();
        let twice = batches.commit(&started).await;

        let now = sofa.started_at();
        let order = sofa.searches()[0].order();
        let ask = steps.open().await.unwrap().remove(0);
        let first = sofa.clone().told(&found(order, 1), now);
        batches.commit(first.batch()).await.unwrap();

        // the step is finished with an errand read before the first find
        let mut late = sofa.clone().told(&found(order, 2), now).batch().clone();
        late.write(Write::ChangedStep(ask.clone().claimed(now)));
        let outdated = batches.commit(&late).await;

        let claimed = |step: &Step| {
            let mut batch = Batch::new();
            batch.write(Write::ChangedStep(step.clone().claimed(now)));
            batch
        };
        batches.commit(&claimed(&ask)).await.unwrap();
        let taken = batches.commit(&claimed(&ask)).await;

        let open = steps.open().await.unwrap();
        let kept = database.errands().find(sofa.id()).await.unwrap().unwrap();
        assert_eq!(twice, Err(CommitError::OutdatedErrand(sofa.id())));
        assert_eq!(outdated, Err(CommitError::OutdatedErrand(sofa.id())));
        assert_eq!(taken, Err(CommitError::OutdatedStep(ask.id())));
        assert_eq!(open, [ask.claimed(now)]);
        assert_eq!(&kept, first.errand());
    }

    #[tokio::test]
    async fn steps_and_errands_tell_what_is_to_be_done_when_and_a_dropped_step_can_be_needed_again()
    {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path).await.unwrap();
        let errands = database.errands();
        let batches = database.batches();
        let steps = database.steps();

        let (sofa, started) = errand(100, 1, &["sofa"]).started().into_parts();
        batches.commit(&started).await.unwrap();
        let now = sofa.started_at();
        let waking = [now, now + Duration::seconds(40)].map(|now| errands.waking(now));
        let [early, late] = waking;
        let woken = [early.await.unwrap(), late.await.unwrap()];

        let away = Trouble::Passing {
            reason: "the broker is away".to_owned(),
            wait: None,
        };
        let ask = steps.open().await.unwrap().remove(0);
        let mut batch = Batch::new();
        let troubled = ask.claimed(now).troubled(&away, now);
        batch.write(Write::ChangedStep(troubled.clone().claimed(now)));
        let skipped = batches.commit(&batch).await;

        let mut batch = Batch::new();
        batch.write(Write::UnneededStep(steps.open().await.unwrap().remove(0)));
        batches.commit(&batch).await.unwrap();
        let dropped = steps.open().await.unwrap();
        let (_, again) = Errand::started(errand(100, 1, &["sofa"])).into_parts();
        let mut needed = Batch::new();
        for write in again.writes() {
            if let Write::NeededStep(_) = write {
                needed.write(write.clone());
            }
        }
        batches.commit(&needed).await.unwrap();

        let open = steps.open().await.unwrap();
        let open = open.iter().map(|step| (step.state(), step.tries())).collect::<Vec<_>>();
        assert_eq!(woken, [vec![], vec![sofa.id()]]);
        assert_eq!(
            errands.next_waking().await.unwrap(),
            Some(now + Duration::seconds(40))
        );
        assert_eq!(skipped, Err(CommitError::OutdatedStep(troubled.id())));
        assert_eq!(dropped, []);
        assert_eq!(open, [(StepState::Due, 0)]);
    }

    #[tokio::test]
    async fn an_errand_has_one_live_message_at_a_time_found_by_its_bot_chat_and_number() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path).await.unwrap();
        let live_messages = database.live_messages();

        let (sofa, started) = errand(100, 1, &["sofa"]).started().into_parts();
        database.batches().commit(&started).await.unwrap();
        let john = sofa.person();
        let message =
            |bot, number| MessageId::new(TelegramId::new(bot), john, MessageNumber::new(number));
        let first = LiveMessage::new(sofa.id(), message(1, 501));
        // the shopper changed bots, which can't edit the first, so the errand goes on in a message of the new one
        let second = LiveMessage::new(sofa.id(), message(2, 510));

        live_messages.put(&first).await.unwrap();
        live_messages.put(&first.with_settled(true)).await.unwrap();
        let settled = live_messages.unsettled(john).await.unwrap();
        live_messages.put(&second).await.unwrap();

        assert_eq!(settled, []);
        assert_eq!(live_messages.unsettled(john).await.unwrap(), [second]);
        assert_eq!(
            live_messages.by_errand(sofa.id()).await.unwrap(),
            Some(second)
        );
        assert_eq!(live_messages.find(first.message()).await.unwrap(), None);
        assert_eq!(live_messages.find(message(1, 510)).await.unwrap(), None);
        assert_eq!(
            live_messages.find(second.message()).await.unwrap(),
            Some(second)
        );
    }
}
