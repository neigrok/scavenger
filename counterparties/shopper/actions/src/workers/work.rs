use counterparty::placing::port::{Broker, BrokerError};
use shopper_domain::errand::Errand;
use shopper_domain::fact::Fact;
use shopper_domain::step::{Trouble, Work};
use time::OffsetDateTime;

use crate::chat::{Chat, ChatError};
use crate::models::{Comparer, ModelError, Sifter};
use crate::repositories::{MarketRepository, StoreError};
use crate::workers::answer::Answer;
use crate::workers::ask::Ask;
use crate::workers::cancel::Cancel;
use crate::workers::compare::Compare;
use crate::workers::sift::Sift;

// does one step, slow as it may be, and brings back a fact: it knows nothing of what its errand does with it
pub struct Worker<'a> {
    ask: Ask<'a>,
    cancel: Cancel<'a>,
    sift: Sift<'a>,
    compare: Compare<'a>,
    answer: Answer<'a>,
}

impl<'a> Worker<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        markets: &'a dyn MarketRepository,
        sifter: &'a dyn Sifter,
        comparer: &'a dyn Comparer,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            ask: Ask::new(broker, markets),
            cancel: Cancel::new(broker),
            sift: Sift::new(broker, sifter),
            compare: Compare::new(broker, markets, comparer),
            answer: Answer::new(broker, chat),
        }
    }

    pub async fn run(
        &self,
        work: Work,
        errand: &Errand,
        now: OffsetDateTime,
    ) -> Result<Fact, Trouble> {
        match work {
            Work::Ask(order) => self.ask.run(errand, order, now).await,
            Work::Cancel(order) => self.cancel.run(order).await,
            Work::Sift { revision, round } => self.sift.run(errand, revision, round).await,
            Work::Compare { revision, round } => self.compare.run(errand, revision, round).await,
            Work::Answer { revision, round } => self.answer.run(errand, revision, round).await,
        }
    }
}

// what can be done about each trouble, as far as a step goes: wait for it to pass, or not
pub fn broker_trouble(error: BrokerError) -> Trouble {
    let reason = error.to_string();

    match error {
        BrokerError::Unreachable { .. }
        | BrokerError::TokenRefused { .. }
        | BrokerError::Unreadable { .. } => Trouble::Passing { reason, wait: None },
        BrokerError::Refused { status, .. } if status.is_server_error() => {
            Trouble::Passing { reason, wait: None }
        }
        BrokerError::Refused { .. } | BrokerError::CursorUnknown { .. } => {
            Trouble::Lasting { reason }
        }
    }
}

// the store is on the same machine: what keeps it from answering passes
pub fn store_trouble(error: StoreError) -> Trouble {
    Trouble::Passing {
        reason: error.to_string(),
        wait: None,
    }
}

pub fn chat_trouble(error: ChatError) -> Trouble {
    let reason = error.to_string();

    match error {
        ChatError::Unavailable { .. } => Trouble::Passing { reason, wait: None },
        ChatError::Flooded { wait, .. } => Trouble::Passing {
            reason,
            wait: Some(time::Duration::seconds(wait.as_secs() as i64)),
        },
        ChatError::Refused { .. } => Trouble::Lasting { reason },
    }
}

// a model that gave no use this time may give some the next
pub fn model_trouble(error: ModelError) -> Trouble {
    Trouble::Passing {
        reason: error.to_string(),
        wait: None,
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
    use counterparty::placing::ids::{ClientId, OrderId as BrokerOrderId};
    use counterparty::placing::log::EventKind;
    use counterparty::placing::orders::OrderState;
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::{FakeBroker, FakeFinding};
    use shopper_domain::goal::{Goal, GoalChange, NewInquiry, WantChange, WantNumber};
    use shopper_domain::market::Segment;
    use shopper_domain::needs::{Judged, Meets, Need, Weight};
    use shopper_domain::report;
    use shopper_domain::research::{Assessment, Research};
    use shopper_domain::step::{Lane, StepState};
    use time::macros::datetime;
    use time::{Duration, OffsetDateTime};

    use super::*;
    use crate::errands::start_errand::StartErrand;
    use crate::errands::wake_errands::WakeErrands;
    use crate::errands::watch_errand::WatchErrand;
    use crate::log::follow_log::FollowLog;
    use crate::repositories::{CursorRepository, ErrandRepository, StepRepository};
    use crate::steps::claim_step::{Claim, ClaimStep};
    use crate::steps::finish_step::FinishStep;
    use crate::testing::{FakeChat, FakeCursor, FakeErrands, FakeModels, errand};

    struct Shopper {
        broker: FakeBroker,
        errands: FakeErrands,
        models: FakeModels,
        chat: FakeChat,
    }

    impl Shopper {
        fn new() -> Self {
            let shopper = ClientId::new("shopper".to_owned());
            let connection = Connection::new("http://broker.test/".parse().unwrap(), shopper);
            let shops = ["big-shop", "car-shop"].map(|shop| {
                let id = ClientId::new(shop.to_owned());
                let title = shop.replace('-', " ");
                let registered_at = datetime!(2026-01-01 9:00 UTC);

                (
                    Counterparty::new(
                        id,
                        title,
                        None,
                        registered_at,
                        CounterpartyState::Registered,
                    ),
                    None,
                )
            });

            Self {
                broker: FakeBroker::new(connection, shops.to_vec()),
                errands: FakeErrands::new(),
                models: FakeModels::new(),
                chat: FakeChat::new(),
            }
        }

        // does every step there is to do now, as its workers would one after another
        async fn work(&self, now: OffsetDateTime) {
            let claim_step = ClaimStep::new(&self.errands, &self.errands, &self.errands);
            let finish_step = FinishStep::new(&self.errands, &self.errands);
            let worker = Worker::new(
                &self.broker,
                &self.errands,
                &self.models,
                &self.models,
                &self.chat,
            );

            for lane in [Lane::Broker, Lane::Models, Lane::Chat, Lane::Broker] {
                while let Claim::Claimed { step, errand } = claim_step.run(lane, now).await.unwrap()
                {
                    let brought = worker.run(step.work(), &errand, now).await;
                    finish_step.run(step, brought, now).await.unwrap();
                }
            }
        }
    }

    #[tokio::test]
    async fn errands_worked_side_by_side_are_each_answered_with_their_own_finds_and_cancel_their_orders()
     {
        let shopper = Shopper::new();
        let cursor = FakeCursor::new();
        let errands = &shopper.errands;
        let follow_log = FollowLog::new(&shopper.broker, &cursor, errands, errands, errands);
        let sofa = errand(100, 1, &["grey sofa", "blue sofa"]);
        let bike = errand(200, 1, &["bike"]);
        let now = sofa.started_at();

        // the shopper follows the log from where it was when it first started
        cursor.put(&shopper.broker.log_end().await.unwrap()).await.unwrap();
        for errand in [&sofa, &bike] {
            StartErrand::new(errands, errands)
                .run(errand.person(), errand.id(), errand.goal().clone(), now)
                .await
                .unwrap();
        }
        shopper.work(now).await;

        let order = |errand: &Errand, want: usize| {
            BrokerOrderId::new(errand.id().order(&errand.goal().wants()[want]).uuid())
        };
        for (order, title) in [
            (order(&sofa, 0), "Grey sofa"),
            (order(&sofa, 1), "Blue sofa"),
            (order(&bike, 0), "Bike"),
        ] {
            let finding = FakeFinding::new("big-shop", order, 1, title)
                .with_reference(title)
                .with_file("1.jpg", "photo", "a photo")
                .with_file(
                    "record.json",
                    "record",
                    "From 2020, see https://shop.test/1",
                );
            shopper.broker.post(&finding).await;
            let looked = EventKind::OfferLooked {
                order,
                counterparty: ClientId::new("big-shop".to_owned()),
                missed: None,
            };
            shopper.broker.happen(looked).await;
        }

        // the car shop keeps being turned away when it looks for sofas, and says nothing of the bike, so there alone it
        // is waited for
        for order in [order(&sofa, 0), order(&sofa, 1)] {
            let turned_away = EventKind::OfferLooked {
                order,
                counterparty: ClientId::new("car-shop".to_owned()),
                missed: Some("Turned away".to_owned()),
            };
            shopper.broker.happen(turned_away).await;
        }
        follow_log.run(now).await.unwrap();
        shopper.work(now).await;

        let early = shopper.chat.done().await;
        let later = now + Duration::seconds(40);
        WakeErrands::new(errands, errands).run(later).await.unwrap();
        shopper.work(later).await;

        assert_eq!(
            early,
            ["to 100: grey sofa or blue sofa ends in Grey sofa (1.jpg), Blue sofa (1.jpg)"]
        );
        assert_eq!(
            shopper.chat.done().await,
            [
                "to 100: grey sofa or blue sofa ends in Grey sofa (1.jpg), Blue sofa (1.jpg)",
                "to 200: bike ends in Bike (1.jpg)",
            ]
        );
        assert_eq!(
            shopper.models.read().await,
            [
                "compared Grey sofa for grey sofa: From 2020, see ",
                "compared Blue sofa for blue sofa: From 2020, see ",
                "compared Bike for bike: From 2020, see ",
            ]
        );
        assert_eq!(
            shopper.broker.asked().await,
            [
                r#"publish {"want":"grey sofa"}"#,
                r#"publish {"want":"blue sofa"}"#,
                r#"publish {"want":"bike"}"#,
                r#"cancel {"want":"grey sofa"}"#,
                r#"cancel {"want":"blue sofa"}"#,
                r#"cancel {"want":"bike"}"#,
            ]
        );
        assert_eq!(StepRepository::open(errands).await.unwrap(), []);
        assert_eq!(
            ErrandRepository::open(errands, sofa.person()).await.unwrap(),
            []
        );
    }

    #[tokio::test]
    async fn a_watched_errand_asks_again_for_as_long_as_it_lasts_and_tells_only_what_beats_its_picks()
     {
        let shopper = Shopper::new();
        let cursor = FakeCursor::new();
        let errands = &shopper.errands;
        let follow_log = FollowLog::new(&shopper.broker, &cursor, errands, errands, errands);
        let wake_errands = WakeErrands::new(errands, errands);
        let watch_errand = WatchErrand::new(errands, errands);
        let bike = errand(200, 1, &["bike"]);
        let want = &bike.goal().wants()[0];
        let now = bike.started_at();
        let found =
            |order: BrokerOrderId, slot: u64, reference: &str, title: &str| {
                FakeFinding::new("big-shop", order, slot, title)
                    .with_reference(reference)
                    .with_file("record.json", "record", "A bike")
            };

        cursor.put(&shopper.broker.log_end().await.unwrap()).await.unwrap();
        StartErrand::new(errands, errands)
            .run(bike.person(), bike.id(), bike.goal().clone(), now)
            .await
            .unwrap();
        shopper.work(now).await;

        let asked = BrokerOrderId::new(bike.id().order(want).uuid());
        shopper.broker.post(&found(asked, 1, "red", "Red bike")).await;
        follow_log.run(now).await.unwrap();
        let answered_at = now + Duration::seconds(40);
        wake_errands.run(answered_at).await.unwrap();
        shopper.work(answered_at).await;

        let watched_at = now + Duration::minutes(1);
        let month = Duration::days(30);
        watch_errand.run(bike.person(), bike.id(), Some(month), watched_at).await.unwrap();
        shopper.work(watched_at).await;

        // the red bike comes again as it was, and is no news
        let watching = BrokerOrderId::new(bike.id().watch_order(want, 1).uuid());
        shopper.broker.post(&found(watching, 1, "red", "Red bike")).await;
        shopper.broker.post(&found(watching, 2, "blue", "Blue bike")).await;
        let news_at = now + Duration::minutes(2);
        follow_log.run(news_at).await.unwrap();
        shopper.work(news_at).await;
        let gathering = shopper.chat.done().await;

        let round_at = news_at + Duration::minutes(5);
        wake_errands.run(round_at).await.unwrap();
        shopper.work(round_at).await;
        let open = shopper.broker.order(watching).await.unwrap();

        let unwatched_at = round_at + Duration::minutes(1);
        watch_errand.run(bike.person(), bike.id(), None, unwatched_at).await.unwrap();
        shopper.work(unwatched_at).await;
        let cancelled = shopper.broker.order(watching).await.unwrap();

        assert_eq!(gathering, ["to 200: bike ends in Red bike (no photo)"]);
        assert_eq!(
            shopper.chat.done().await,
            [
                "to 200: bike ends in Red bike (no photo)",
                "to 200: bike has news: Blue bike (no photo)",
            ]
        );
        assert_eq!(
            shopper.models.read().await,
            [
                "compared Red bike for bike: A bike",
                "sifted Red bike for bike: A bike",
                "sifted Blue bike for bike: A bike",
                "compared Red bike for bike: A bike",
                "compared Blue bike for bike: A bike",
            ]
        );
        assert_eq!(
            shopper.broker.asked().await,
            [
                r#"publish {"want":"bike"}"#,
                r#"cancel {"want":"bike"}"#,
                r#"publish {"want":"bike"}"#,
                r#"cancel {"want":"bike"}"#,
            ]
        );
        assert_eq!(open.order().active_until(), watched_at + month);
        assert_eq!(
            [open.order().state(), cancelled.order().state()],
            [OrderState::Active, OrderState::Cancelled]
        );
    }

    #[tokio::test]
    async fn a_report_is_asked_for_beside_the_things_and_read_by_whoever_compares_them() {
        let shopper = Shopper::new();
        let cursor = FakeCursor::new();
        let errands = &shopper.errands;
        let follow_log = FollowLog::new(&shopper.broker, &cursor, errands, errands, errands);
        let sofa = errand(100, 1, &["grey sofa"]);
        let now = sofa.started_at();
        let lasting = GoalChange {
            inquiries_added: vec![NewInquiry::new("Grey sofa", &["Does it last?".to_owned()])],
            ..GoalChange::default()
        };
        let goal = sofa.goal().changed(&lasting).unwrap();

        cursor.put(&shopper.broker.log_end().await.unwrap()).await.unwrap();
        let start_errand = StartErrand::new(errands, errands);
        start_errand.run(sofa.person(), sofa.id(), goal.clone(), now).await.unwrap();
        shopper.work(now).await;

        let things = BrokerOrderId::new(sofa.id().order(&goal.wants()[0]).uuid());
        let report = BrokerOrderId::new(sofa.id().report_order(&goal.inquiries()[0]).uuid());
        let found = FakeFinding::new("big-shop", things, 1, "Grey sofa").with_file(
            "record.json",
            "record",
            "900 AED",
        );
        let unreadable = FakeFinding::new("car-shop", report, 1, "Report: Grey sofa").with_file(
            "report.json",
            "report",
            "It lasts.",
        );
        let reported = FakeFinding::new("big-shop", report, 2, "Report: Grey sofa").with_file(
            "report.json",
            "report",
            r#"{
                "about": "Grey sofa",
                "answers": [{
                    "question": "Does it last?",
                    "in_short": "It does.",
                    "claims": [{
                        "says": "It lasts ten years.", "who": "A test", "when": null,
                        "url": "https://example.com/tests/1"
                    }, {
                        "says": "It is lovely.", "who": "A shop", "when": null, "url": "shop"
                    }]
                }]
            }"#,
        );
        for finding in [&found, &unreadable, &reported] {
            shopper.broker.post(finding).await;
        }
        follow_log.run(now).await.unwrap();

        let later = now + Duration::seconds(40);
        WakeErrands::new(errands, errands).run(later).await.unwrap();
        shopper.work(later).await;

        assert_eq!(
            shopper.broker.asked().await[..2],
            [
                r#"publish {"want":"grey sofa"}"#,
                r#"publish {"answer":"report","extra":{"questions":["Does it last?"]},"want":"Grey sofa"}"#,
            ]
        );
        assert_eq!(
            shopper.models.read().await,
            [
                "compared Grey sofa for grey sofa: 900 AED",
                "compared knowing: It lasts ten years.",
            ]
        );
    }

    #[tokio::test]
    async fn an_errand_that_names_no_thing_is_researched_by_another_counterparty_and_then_looked_for()
     {
        let shopper = Shopper::new();
        let cursor = FakeCursor::new();
        let errands = &shopper.errands;
        let follow_log = FollowLog::new(&shopper.broker, &cursor, errands, errands, errands);
        let wake_errands = WakeErrands::new(errands, errands);
        let sofa = errand(100, 1, &["grey sofa"]);
        let now = sofa.started_at();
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

        cursor.put(&shopper.broker.log_end().await.unwrap()).await.unwrap();
        let start_errand = StartErrand::new(errands, errands);
        start_errand.run(sofa.person(), sofa.id(), goal, now).await.unwrap();
        shopper.work(now).await;

        let research = BrokerOrderId::new(sofa.id().research_order().uuid());
        let researched = FakeFinding::new("researcher", research, 1, "Research: A sofa that lasts")
            .with_file(
                "research.json",
                "research",
                r#"{
                    "about": "A sofa that lasts",
                    "guide": [{
                        "says": "Grey sofas take claws best",
                        "claims": [{"says": "It lasts ten years.", "who": "A test", "when": null, "url": "https://example.com/tests/1"}]
                    }],
                    "wants": [{"name": "Grey sofa", "terms": {"want": "Grey sofa"}, "segment": null, "judged": [
                        {"need": "No sharp edges", "meets": "yes", "why": "round arms", "claim": {"says": "Round arms.", "who": "A test", "when": null, "url": "https://example.com/tests/2"}},
                        {"need": "Cheap", "meets": "no", "why": "dear", "claim": null}
                    ]}],
                    "needs": [{"what": "No sharp edges", "weight": "safety", "why": "a toddler at home"}],
                    "notes": "A big dog"
                }"#,
            );
        shopper.broker.post(&researched).await;
        let concluded_at = now + Duration::minutes(10);
        follow_log.run(concluded_at).await.unwrap();
        shopper.work(concluded_at).await;

        let concluded = ErrandRepository::find(errands, sofa.id()).await.unwrap().unwrap();
        let things = BrokerOrderId::new(concluded.id().order(&concluded.goal().wants()[0]).uuid());
        let found = FakeFinding::new("big-shop", things, 1, "Grey sofa").with_file(
            "record.json",
            "record",
            "900 AED",
        );
        shopper.broker.post(&found).await;
        follow_log.run(concluded_at).await.unwrap();
        let compared_at = concluded_at + Duration::seconds(40);
        wake_errands.run(compared_at).await.unwrap();
        shopper.work(compared_at).await;

        let guide = concluded.research().and_then(Research::guide).unwrap();
        assert_eq!(
            shopper.broker.asked().await,
            [
                r#"publish {"answer":"research","extra":{"brief":"A sofa for a family with a big dog","needs":[{"weight":"safety","what":"No sharp edges","why":"a toddler at home"}],"notes":""},"want":"A sofa that lasts"}"#,
                r#"cancel {"answer":"research","extra":{"brief":"A sofa for a family with a big dog","needs":[{"weight":"safety","what":"No sharp edges","why":"a toddler at home"}],"notes":""},"want":"A sofa that lasts"}"#,
                r#"publish {"want":"Grey sofa"}"#,
                r#"cancel {"want":"Grey sofa"}"#,
            ]
        );
        let sharp = Need::new("No sharp edges", Weight::Safety, "a toddler at home");
        let round_arms =
            report::Claim::new("Round arms.", "A test", None, "https://example.com/tests/2");
        let grey = Assessment::new(
            "Grey sofa",
            vec![Judged::new(&sharp, Meets::Yes, "round arms").with_source(Some(round_arms))],
        );
        assert_eq!(guide[0].says(), "Grey sofas take claws best");
        assert_eq!(
            concluded.research().map(Research::assessments),
            Some(&[grey][..])
        );
        assert_eq!(concluded.goal().notes(), "A big dog");
        assert_eq!(
            shopper.models.read().await,
            ["compared Grey sofa for Grey sofa: 900 AED"]
        );
        assert_eq!(
            shopper.chat.done().await,
            ["to 100: A sofa that lasts ends in Grey sofa (no photo)"]
        );
    }

    #[tokio::test]
    async fn a_market_is_asked_for_beside_the_things_and_read_by_whoever_compares_them_all_week() {
        let shopper = Shopper::new();
        let cursor = FakeCursor::new();
        let errands = &shopper.errands;
        let follow_log = FollowLog::new(&shopper.broker, &cursor, errands, errands, errands);
        let wake_errands = WakeErrands::new(errands, errands);
        let start_errand = StartErrand::new(errands, errands);
        let sofas = Segment::new(r#"{"want":"sofa","location":"Dubai"}"#);
        let priced = GoalChange {
            changed: vec![WantChange {
                number: WantNumber::new(1),
                name: None,
                terms: None,
                segment: Some(sofas.clone()),
            }],
            ..GoalChange::default()
        };
        let grey = errand(100, 1, &["grey sofa"]);
        let blue = errand(100, 2, &["blue sofa"]);
        let found = |errand: &Errand, title: &str| {
            let order = errand.id().order(&errand.goal().wants()[0]);
            FakeFinding::new("big-shop", BrokerOrderId::new(order.uuid()), 1, title).with_file(
                "record.json",
                "record",
                "900 AED",
            )
        };

        cursor.put(&shopper.broker.log_end().await.unwrap()).await.unwrap();
        let now = grey.started_at();
        let goal = grey.goal().changed(&priced).unwrap();
        start_errand.run(grey.person(), grey.id(), goal, now).await.unwrap();
        shopper.work(now).await;

        let market = BrokerOrderId::new(grey.id().market_order(sofas.id()).uuid());
        let told = FakeFinding::new("big-shop", market, 1, "Market: sofas in Dubai, 2 listings")
            .with_file(
                "market.txt",
                "market",
                "Sofas, in Dubai, on Big Shop.\n\nAED 500 · 1 · Old sofa\nAED 2,000 · 2 · New sofa",
            )
            .with_file("listings.jsonl", "listings", "");
        for finding in [&found(&grey, "Grey sofa"), &told] {
            shopper.broker.post(finding).await;
        }
        follow_log.run(now).await.unwrap();
        let compared_at = now + Duration::seconds(90);
        wake_errands.run(compared_at).await.unwrap();
        shopper.work(compared_at).await;

        // six days on, another errand that names the same segment reads the market as it was told
        let next_week = now + Duration::days(6);
        let goal = blue.goal().changed(&priced).unwrap();
        start_errand.run(blue.person(), blue.id(), goal, next_week).await.unwrap();
        shopper.work(next_week).await;
        shopper.broker.post(&found(&blue, "Blue sofa")).await;
        follow_log.run(next_week).await.unwrap();
        let compared_again_at = next_week + Duration::seconds(40);
        wake_errands.run(compared_again_at).await.unwrap();
        shopper.work(compared_again_at).await;

        assert_eq!(
            shopper.broker.asked().await,
            [
                r#"publish {"want":"grey sofa"}"#,
                r#"publish {"answer":"market","location":"Dubai","want":"sofa"}"#,
                r#"cancel {"want":"grey sofa"}"#,
                r#"publish {"want":"blue sofa"}"#,
                r#"cancel {"want":"blue sofa"}"#,
            ]
        );
        assert_eq!(
            shopper.models.read().await,
            [
                "compared Grey sofa for grey sofa: 900 AED",
                "compared pricing grey sofa by: AED 500 · 1 · Old sofa; AED 2,000 · 2 · New sofa",
                "compared Blue sofa for blue sofa: 900 AED",
                "compared pricing blue sofa by: AED 500 · 1 · Old sofa; AED 2,000 · 2 · New sofa",
            ]
        );
    }

    #[tokio::test]
    async fn an_order_whose_answer_was_lost_is_published_again_as_the_same_one() {
        let shopper = Shopper::new();
        let errands = &shopper.errands;
        let sofa = errand(100, 1, &["grey sofa"]);
        let now = sofa.started_at();
        shopper.broker.lose_answer_to("publish").await;

        StartErrand::new(errands, errands)
            .run(sofa.person(), sofa.id(), sofa.goal().clone(), now)
            .await
            .unwrap();
        shopper.work(now).await;
        shopper.work(now + Duration::seconds(1)).await;

        let end = shopper.broker.log_end().await.unwrap();
        let published = errands.steps().await;
        let published = published.iter().map(|step| (step.state(), step.tries()));
        assert_eq!(shopper.broker.asked().await.len(), 2);
        assert_eq!(end.after().value(), 1);
        assert_eq!(published.collect::<Vec<_>>(), [(StepState::Done, 2)]);
    }
}
