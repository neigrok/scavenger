use std::collections::BTreeMap;

use shopper_actions::purchases::advise::Advise;
use shopper_actions::repositories::{
    Batches, CheckRepository, CommitError, KindRepository, ListingRepository, PurchaseRepository,
    SellerAnswerRepository, TaskReportRepository,
};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::advice::{AdviceDraft, AdvisedDraft};
use shopper_domain::buying::check::{Check, Checked, Correction};
use shopper_domain::buying::condition::{Condition, Test};
use shopper_domain::buying::criteria::{
    Comparison, Concern, Criteria, Limit, PriceDriver, Scale, Score, SetAside, Wish, YearlyCost,
};
use shopper_domain::buying::kind::{Kind, KindFact, KindName, Source};
use shopper_domain::buying::offer::{Currency, Money, Offer};
use shopper_domain::buying::omission::{Omission, Stage};
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::seller_answer::SellerAnswer;
use shopper_domain::buying::value::{Number, Value, Variable};
use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber, Mark};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::task_report::ReportBody;
use time::macros::datetime;
use uuid::Uuid;

use crate::seeded::{Seeded, TaskStores};

fn criteria() -> Criteria {
    let model = Variable::new("model");
    let not_torn = Test::NoneOf(vec![Value::Flag(true)]);
    let grades = vec![
        (Value::text("Alpha"), Score::new(100)),
        (Value::text("Beta"), Score::new(40)),
    ];
    let even = Scale::Even {
        nothing: Number::new(2000.0),
        full: Number::new(500.0),
    };

    Criteria::new(
        Currency::new("AED"),
        vec![Limit::new(
            Condition::new(Variable::new("torn"), not_torn),
            "to be sat on",
        )],
        vec![
            Wish::new(
                Concern::Fit,
                model.clone(),
                30,
                Scale::Graded(grades),
                "it is softer",
            ),
            Wish::new(
                Concern::Cost,
                Variable::new("price"),
                20,
                even,
                "to spend less",
            ),
        ],
        Comparison::new(
            vec![model],
            vec![PriceDriver::new(Variable::new("age"), Number::new(1.0))],
        ),
        vec![YearlyCost::new(
            Variable::new("cleaning_a_year"),
            Number::new(10.0),
        )],
        Number::new(3.0),
        Score::new(60),
    )
    .unwrap()
    .with_set_aside(vec![SetAside::new(
        Variable::new("noise"),
        "nobody measures it",
    )])
}

#[tokio::test]
async fn a_purchase_with_its_offers_kinds_checks_and_advice_is_read_as_it_was_kept() {
    let seeded = Seeded::new(Seeded::task()).await;
    let stores = TaskStores::new(&seeded.database);
    let now = datetime!(2026-01-01 10:00 UTC);
    let task = seeded.task.id();
    let shop = CounterpartyId::new("big-shop");

    let place = FindingPlace::new(OrderId::new(Uuid::from_u128(7)), 1);
    let money = |amount: f64| Money::new(Number::new(amount), Currency::new("AED"));
    let attributes = BTreeMap::from([
        (Variable::new("model"), Value::text("Alpha")),
        (Variable::new("age"), Value::number(2.0)),
        (Variable::new("washable"), Value::Flag(true)),
    ]);
    let found = Listing::new(
        task,
        ListingNumber::new(1),
        ItemId::found(&shop, None, place),
        shop,
        place,
        "Sofa Alpha",
        None,
    )
    .with_offer(Offer::new(Some(money(1000.0)), attributes.clone()));
    let cheaper = found.clone().delivered_again(
        FindingPlace::new(OrderId::new(Uuid::from_u128(8)), 4),
        "Sofa Alpha, reduced",
        None,
        Offer::new(Some(money(800.0)), attributes),
    );

    let alpha = Condition::new(
        Variable::new("model"),
        Test::OneOf(vec![Value::text("Alpha")]),
    );
    let fact = KindFact::new(
        Variable::new("cleaning_a_year"),
        Value::number(100.0),
        Source::new("Cleaning is 100 a year", "https://alpha.test"),
    )
    .with_told_of(BTreeMap::from([(Variable::new("age"), Number::new(1.0))]));
    let unfound = vec![Variable::new("lasts")];
    let kind = Kind::new(KindName::new("Alpha"), vec![alpha], vec![fact], unfound).unwrap();
    let torn = Correction::new(Variable::new("torn"), Value::Flag(false), "not torn");
    let check = Check::new(
        task,
        cheaper.number(),
        cheaper.place(),
        Checked::new(vec![torn], vec!["Only one photo".to_owned()]),
        now,
    );
    let answered = |smells: bool| {
        let variable = Variable::new("smells");
        let value = Value::Flag(smells);

        SellerAnswer::new(task, cheaper.number(), variable, value, "of nothing", now)
    };
    let omission = Omission::new(
        "for my cat",
        Variable::new("tears_easily"),
        "it would be torn",
    );
    let decided = Purchase::new(task).decided_by(criteria());
    let purchase = decided.clone().read_by_sceptic(Stage::Finalists, 1, vec![omission]);

    seeded.write(Write::NewPurchase(Purchase::new(task))).await;
    seeded.write(Write::ChangedPurchase(decided)).await;
    seeded.write(Write::ChangedPurchase(purchase.clone())).await;
    seeded.write(Write::Listing(found.clone())).await;
    stores.listings.set_mark(task, found.number(), Some(Mark::Liked)).await.unwrap();
    seeded.write(Write::Listing(cheaper.clone())).await;
    seeded.write(Write::NewKind(kind.clone())).await;
    seeded.write(Write::Check(check.clone())).await;
    seeded.write(Write::SellerAnswer(answered(true))).await;
    seeded.write(Write::SellerAnswer(answered(false))).await;

    let kept = stores.listings.by_task(task).await.unwrap();
    assert_eq!(stores.purchases.find(task).await.unwrap(), Some(purchase));
    assert_eq!(kept, [cheaper.clone().with_mark(Some(Mark::Liked))]);
    assert_eq!(stores.kinds.all().await.unwrap(), [kind]);
    assert_eq!(stores.checks.by_task(task).await.unwrap(), [check]);
    assert_eq!(
        stores.seller_answers.by_task(task).await.unwrap(),
        [answered(false)]
    );

    let draft = AdviceDraft {
        words: "Take it".to_owned(),
        lead: Some(AdvisedDraft {
            listing: cheaper.number(),
            name: "Sofa Alpha".to_owned(),
            speaks_for: vec!["It is soft".to_owned(), "It is washable".to_owned()],
            speaks_against: vec!["It is grey".to_owned()],
            to_ask: vec!["For more photos".to_owned()],
        }),
        runner_up: None,
        nearest: None,
        ask_first: None,
    };
    let advised = Advise::new(stores.tables(), &seeded.database.batches())
        .run(task, &draft, true, now)
        .await
        .unwrap();
    assert!(matches!(advised.body(), ReportBody::Advice(_)));
    assert_eq!(stores.reports.by_task(task).await.unwrap(), [advised]);
}

#[tokio::test]
async fn a_kind_two_purchases_look_up_at_once_is_outdated_for_the_later_one() {
    let seeded = Seeded::new(Seeded::task()).await;
    let batches = seeded.database.batches();
    let covers = Condition::new(
        Variable::new("model"),
        Test::OneOf(vec![Value::text("Alpha")]),
    );
    let fact = KindFact::new(
        Variable::new("softness"),
        Value::number(80.0),
        Source::new("Softness: 80", "https://alpha.test"),
    );
    let kind = Kind::new(KindName::new("Alpha"), vec![covers], vec![fact], Vec::new()).unwrap();

    let mut errors = Vec::new();
    for write in [
        Write::NewKind(kind.clone()),
        Write::NewKind(kind.clone()),
        Write::ChangedKind(kind.clone().learned(kind.clone())),
        Write::ChangedKind(kind.clone().learned(kind.clone())),
    ] {
        let mut batch = Batch::new();
        batch.write(write);
        let result = batches.commit(&batch).await;
        errors.push(matches!(result, Err(CommitError::OutdatedKind(_))));
    }

    assert_eq!(errors, [false, true, false, true]);
}
