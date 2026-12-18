use shopper_domain::candidate::{Candidate, CandidateNumber, Find, FindingPlace, ItemId};
use shopper_domain::goal::{Check, Goal, NewWant, Terms, Weight};
use shopper_domain::report::{Answered, Claim, Report};
use shopper_domain::search::{CounterpartyId, OrderId};
use uuid::Uuid;

pub fn sofa_goal() -> Goal {
    let wants = [
        NewWant::new("grey sofa", Terms::new(r#"{"want":"grey sofa"}"#)),
        NewWant::new("blue sofa", Terms::new(r#"{"want":"blue sofa"}"#)),
    ];
    let checks = vec![
        Check::new("Fits a wall of 2 m", Weight::Must),
        Check::new("Washable cover", Weight::Nice),
    ];

    Goal::new("A sofa", "", &wants, &[], checks, "No leather").unwrap()
}

pub fn sofa(number: u32) -> Candidate {
    let shop = CounterpartyId::new("big-shop");
    let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
    let item = ItemId::found(&shop, None, place);
    let find = Find::new(item, shop, place, &format!("Sofa {number}"), None);

    Candidate::new(CandidateNumber::new(number), find)
}

pub fn sofa_report() -> Report {
    let url = "https://example.com/sofas/1";
    let legs = Claim::new("The legs come off.", "owners on a forum", None, url);
    let recall = Claim::new(
        "100 were recalled for it.",
        "A recall",
        Some("Jan 2026"),
        url,
    );

    Report::new(
        "Grey sofa",
        vec![
            Answered::new("What breaks?", Some("The legs."), vec![legs, recall]),
            Answered::new("Is it comfortable?", None, Vec::new()),
        ],
    )
}
