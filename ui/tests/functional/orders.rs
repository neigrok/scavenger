use std::sync::Arc;

use axum::http::StatusCode;
use seeker::findings::{Envelope, StoredFile};
use seeker::ids::{ClientId, FileName, OrderId, Seq};
use seeker::orders::{Answer, Answered, Looked, Offer, OrderEnd};
use seeker::port::BrokerError;
use seeker::slots::{Slot, SlotEnd};
use time::macros::datetime;
use uuid::uuid;

use crate::harness::{FakeBroker, OrderOf, get, get_from_host, post};

#[tokio::test]
async fn lists_orders_newest_first_and_refuses_a_state_it_doesnt_know() {
    let red_bicycle = OrderOf {
        id: uuid!("11111111-1111-1111-1111-111111111111"),
        seeker: "manual-seeker",
        series: None,
        published_at: datetime!(2026-01-01 10:00 UTC),
        active_until: datetime!(2026-01-01 10:05 UTC),
        content: r#"{"want":"Red bicycle"}"#,
        end: Some(OrderEnd::Expired {
            at: datetime!(2026-01-01 10:05 UTC),
        }),
    };
    let blue_kettle = OrderOf {
        id: uuid!("22222222-2222-2222-2222-222222222222"),
        seeker: "ui-seeker",
        series: Some(uuid!("44444444-4444-4444-4444-444444444444")),
        published_at: datetime!(2026-01-01 11:00 UTC),
        active_until: datetime!(2026-01-01 12:00 UTC),
        content: r#"{"want": "Blue kettle", "note": "any colour, any size, as long as it boils water quietly"}"#,
        end: Some(OrderEnd::Cancelled {
            at: datetime!(2026-01-01 11:30 UTC),
        }),
    };
    let green_lamp = OrderOf {
        id: uuid!("33333333-3333-3333-3333-333333333333"),
        seeker: "ui-seeker",
        series: None,
        published_at: datetime!(2026-01-01 12:00 UTC),
        active_until: datetime!(2026-01-01 13:00 UTC),
        content: r#"{"want":"Green lamp"}"#,
        end: None,
    };
    let broker = Arc::new(FakeBroker::with_orders(
        vec![red_bicycle.build(), blue_kettle.build(), green_lamp.build()],
        vec![],
        vec![],
    ));

    let listed = get(broker.clone(), "/orders?seeker=ui-seeker").await;
    let refused = get(broker.clone(), "/orders?state=lost&seeker=ui-seeker").await;
    let mistyped = get(broker.clone(), "/orders?seeker=John%20Doe").await;

    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(
        listed.main(),
        [
            "Orders",
            "Publish an order",
            "1–3 of 3, newest first",
            "State",
            "any",
            "active",
            "expired",
            "cancelled",
            "Seeker",
            "Series",
            "Filter",
            "Clear",
            "Published",
            "Order",
            "Seeker",
            "State",
            "Content",
            "Ends",
            "2026-01-01 12:00:00 UTC",
            "33333333",
            "ui-seeker",
            "active",
            r#"{"want":"Green lamp"}"#,
            "until 2026-01-01 13:00:00 UTC",
            "2026-01-01 11:00:00 UTC",
            "22222222",
            "ui-seeker",
            "cancelled",
            r#"{"want": "Blue kettle", "note": "any colour, any size, as long as it boils water…"#,
            "cancelled 2026-01-01 11:30:00 UTC",
            "2026-01-01 10:00:00 UTC",
            "11111111",
            "manual-seeker",
            "expired",
            r#"{"want":"Red bicycle"}"#,
            "expired 2026-01-01 10:05:00 UTC",
        ]
    );
    assert_eq!(
        listed.links(),
        [
            "/orders/new",
            "/orders",
            "/orders/33333333-3333-3333-3333-333333333333",
            "/orders?seeker=ui-seeker",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/orders?seeker=ui-seeker",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/orders?seeker=manual-seeker",
        ]
    );
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        refused.main(),
        [
            "Orders",
            "Publish an order",
            r#"State: "lost" isn't active, expired or cancelled"#,
            "State",
            "any",
            "active",
            "expired",
            "cancelled",
            "Seeker",
            "Series",
            "Filter",
            "Clear",
        ]
    );
    assert_eq!(
        (mistyped.status, mistyped.main()[2].as_str()),
        (
            StatusCode::BAD_REQUEST,
            r#"Seeker: "John Doe" isn't a client id: 1 to 64 characters of a-z, 0-9 and -"#
        )
    );
    assert_eq!(
        broker.asked(),
        [
            "orders seeker=ui-seeker offset=0 limit=1",
            "orders seeker=ui-seeker offset=0 limit=3"
        ]
    );
}

#[tokio::test]
async fn shows_an_order_with_its_content_as_sent_its_offers_and_its_slots() {
    let order_id = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
    let order = OrderOf {
        id: order_id.uuid(),
        seeker: "ui-seeker",
        series: None,
        published_at: datetime!(2026-01-01 10:00 UTC),
        active_until: datetime!(2026-01-01 12:00 UTC),
        content: "{\"want\": \"Red bicycle\",  \"max_price\":1.50e3,\n \"colour\":\"red\"}",
        end: None,
    };

    let finder = |name: &str| ClientId::new(name.to_string());
    let offered_at = datetime!(2026-01-01 10:00 UTC);
    let offers = vec![
        Offer::new(
            finder("finder-one"),
            offered_at,
            Some(Answered::new(
                Answer::Yes,
                None,
                datetime!(2026-01-01 10:01 UTC),
            )),
            1,
            1,
        )
        .with_looked(Some(Looked::new(
            Some("the second page".to_string()),
            datetime!(2026-01-01 10:03 UTC),
        ))),
        Offer::new(
            finder("finder-two"),
            offered_at,
            Some(Answered::new(
                Answer::No,
                Some("Only sells cars".to_string()),
                datetime!(2026-01-01 10:02 UTC),
            )),
            0,
            0,
        ),
        Offer::new(finder("finder-three"), offered_at, None, 0, 0),
    ];

    let file = |name: &str, media_type: &str| {
        StoredFile::new(
            FileName::new(name.to_string()).unwrap(),
            media_type.to_string(),
            2048,
            format!("sha256 of {name}"),
            None,
        )
    };
    let found = SlotEnd::Ready {
        at: datetime!(2026-01-01 10:30 UTC),
        envelope: Envelope::new(
            datetime!(2026-01-01 10:20 UTC),
            "Red bicycle by the canal".to_string(),
            None,
            None,
        ),
        posted_seq: Seq::new(40),
    };
    let slots = vec![
        Slot::new(
            order_id,
            1,
            finder("finder-one"),
            vec![file("photos/front.jpg", "image/jpeg")],
            datetime!(2026-01-01 10:10 UTC),
            Some(found),
        ),
        Slot::new(
            order_id,
            2,
            finder("finder-one"),
            vec![file("draft.jpg", "image/jpeg")],
            datetime!(2026-01-01 10:35 UTC),
            Some(SlotEnd::Released {
                at: datetime!(2026-01-01 10:40 UTC),
            }),
        ),
        Slot::new(
            order_id,
            3,
            finder("finder-one"),
            vec![file("half.jpg", "image/jpeg")],
            datetime!(2026-01-01 10:50 UTC),
            None,
        ),
    ];
    let broker = Arc::new(FakeBroker::with_orders(vec![order.build()], offers, slots));

    let shown = get(
        broker.clone(),
        "/orders/11111111-1111-1111-1111-111111111111",
    )
    .await;
    let unknown = get(broker.clone(), "/orders/abc").await;

    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(
        shown.content(),
        "{\"want\": \"Red bicycle\",  \"max_price\":1.50e3,\n \"colour\":\"red\"}"
    );
    assert_eq!(
        shown.main(),
        [
            "Order 11111111",
            "active",
            "Id",
            "11111111-1111-1111-1111-111111111111",
            "Seeker",
            "ui-seeker",
            "Published",
            "2026-01-01 10:00:00 UTC",
            "Ends",
            "until 2026-01-01 12:00:00 UTC",
            "Cancel this order",
            "Content",
            "{\"want\": \"Red bicycle\",  \"max_price\":1.50e3,\n \"colour\":\"red\"}",
            "Offers",
            "1 yes · 1 no · 1 unanswered — findings: 1, slots open: 1",
            "Finder",
            "Answer",
            "Reason",
            "Offered",
            "Answered",
            "Looked",
            "Findings",
            "Slots open",
            "finder-one",
            "yes",
            "2026-01-01 10:00:00 UTC",
            "2026-01-01 10:01:00 UTC",
            "2026-01-01 10:03:00 UTC, missed the second page",
            "1",
            "1",
            "finder-two",
            "no",
            "Only sells cars",
            "2026-01-01 10:00:00 UTC",
            "2026-01-01 10:02:00 UTC",
            "0",
            "0",
            "finder-three",
            "none",
            "2026-01-01 10:00:00 UTC",
            "0",
            "0",
            "Slots",
            "1–3 of 3, newest first",
            "Red bicycle by the canal",
            "2026-01-01 10:20:00 UTC",
            "Finder",
            "finder-one",
            "Order",
            "11111111",
            "· slot 1",
            "Slot",
            "Holder",
            "State",
            "Reserved",
            "Closed",
            "Files",
            "3",
            "finder-one",
            "open",
            "2026-01-01 10:50:00 UTC",
            "half.jpg",
            "2",
            "finder-one",
            "released",
            "2026-01-01 10:35:00 UTC",
            "2026-01-01 10:40:00 UTC",
            "draft.jpg",
            "1",
            "finder-one",
            "ready",
            "2026-01-01 10:10:00 UTC",
            "2026-01-01 10:30:00 UTC",
            "photos/front.jpg",
        ]
    );
    assert_eq!(
        shown.links(),
        [
            "/orders?seeker=ui-seeker",
            "/?finder=finder-one",
            "/?finder=finder-two",
            "/?finder=finder-three",
            "/files/11111111-1111-1111-1111-111111111111/1/photos/front.jpg",
            "/?finder=finder-one",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/?finder=finder-one",
            "/?finder=finder-one",
            "#finding-40",
            "/?finder=finder-one",
        ]
    );
    assert_eq!(
        (unknown.status, unknown.main()),
        (
            StatusCode::NOT_FOUND,
            vec![
                "No such order".to_string(),
                r#""abc" isn't an order id"#.to_string()
            ]
        )
    );
    assert_eq!(
        broker.asked(),
        [
            "order 11111111-1111-1111-1111-111111111111",
            "slots of 11111111-1111-1111-1111-111111111111 offset=0 limit=1",
            "slots of 11111111-1111-1111-1111-111111111111 offset=0 limit=3",
        ]
    );
}

#[tokio::test]
async fn publishes_an_order_once_keeping_the_form_through_refusals() {
    let blue_kettle = OrderOf {
        id: uuid!("11111111-1111-1111-1111-111111111111"),
        seeker: "manual-seeker",
        series: None,
        published_at: datetime!(2026-01-01 09:00 UTC),
        active_until: datetime!(2026-01-01 12:00 UTC),
        content: r#"{"want":"Blue kettle"}"#,
        end: None,
    };
    let broker = Arc::new(FakeBroker::with_orders(
        vec![blue_kettle.build()],
        vec![],
        vec![],
    ));
    let red_bicycle = r#"{"want": "Red bicycle",  "max_price":1.50e3}"#;
    let ui = "http://127.0.0.1:7701";
    let form = |id: &'static str, content: &'static str, active_for: &'static str| {
        [("id", id), ("content", content), ("active_for", active_for)]
    };

    let drawn = get(broker.clone(), "/orders/new").await;
    let foreign = post(
        broker.clone(),
        "/orders",
        "http://shop.test",
        &form("55555555-5555-5555-5555-555555555551", red_bicycle, "1h"),
    )
    .await;
    let not_an_object = post(
        broker.clone(),
        "/orders",
        ui,
        &form("55555555-5555-5555-5555-555555555551", "[]", "1h"),
    )
    .await;
    let published = post(
        broker.clone(),
        "/orders",
        ui,
        &form("55555555-5555-5555-5555-555555555551", red_bicycle, "1h"),
    )
    .await;
    let sent_again_with_another_end = post(
        broker.clone(),
        "/orders",
        ui,
        &form("55555555-5555-5555-5555-555555555551", red_bicycle, "1d"),
    )
    .await;
    let on_a_taken_id = post(
        broker.clone(),
        "/orders",
        ui,
        &form("11111111-1111-1111-1111-111111111111", red_bicycle, "1h"),
    )
    .await;

    let unreachable = || BrokerError::Unreachable {
        broker: "http://broker.test/".parse().unwrap(),
        reason: "connection refused".to_string(),
    };
    broker.fail_next(unreachable());
    let unreached = post(
        broker.clone(),
        "/orders",
        ui,
        &form("55555555-5555-5555-5555-555555555552", red_bicycle, "1h"),
    )
    .await;

    broker.fail_next(BrokerError::Refused {
        status: StatusCode::CONFLICT,
        code: "id_conflict".to_string(),
        message: "order 55555555-5555-5555-5555-555555555552 was published with another body"
            .to_string(),
    });
    broker.fail_next(unreachable());
    let unread = post(
        broker.clone(),
        "/orders",
        ui,
        &form("55555555-5555-5555-5555-555555555552", red_bicycle, "1h"),
    )
    .await;

    let rebound = get_from_host(broker.clone(), "rebind.attacker.test:7701", "/orders/new").await;

    let form_text = |note: &[&str], content: &str| {
        let mut text = vec!["Publish an order"];
        text.extend(note);
        text.extend([
            "Content, a JSON object, sent as typed",
            content,
            "Active",
            "for",
            "10 minutes",
            "1 hour",
            "1 day",
            "7 days",
            "until the time below",
            "until (UTC)",
            "Publish",
        ]);
        text.into_iter().map(str::to_string).collect::<Vec<_>>()
    };
    let id_input = |id: &str| {
        [
            ("id".to_string(), id.to_string()),
            ("active_until".to_string(), String::new()),
        ]
    };
    assert_eq!(drawn.main(), form_text(&[], r#"{"want": ""}"#));
    assert_eq!(
        drawn.inputs(),
        id_input("55555555-5555-5555-5555-555555555551")
    );
    assert_eq!(
        (foreign.status, foreign.main()),
        (
            StatusCode::FORBIDDEN,
            vec![
                "This form didn't come from the UI's own pages".to_string(),
                "it was sent from http://shop.test, and the UI is at http://127.0.0.1:7701"
                    .to_string(),
            ]
        )
    );
    assert_eq!(
        (not_an_object.status, not_an_object.main()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            form_text(&["Content is a JSON array, not an object"], "[]")
        )
    );
    assert_eq!(
        [&published, &sent_again_with_another_end]
            .map(|reply| (reply.status, reply.headers["location"].to_str().unwrap())),
        [
            (
                StatusCode::SEE_OTHER,
                "/orders/55555555-5555-5555-5555-555555555551"
            ),
            (
                StatusCode::SEE_OTHER,
                "/orders/55555555-5555-5555-5555-555555555551"
            ),
        ]
    );
    assert_eq!(
        (on_a_taken_id.status, on_a_taken_id.main()),
        (
            StatusCode::CONFLICT,
            form_text(
                &[
                    "id_conflict",
                    "order 11111111-1111-1111-1111-111111111111 was published with another body"
                ],
                red_bicycle
            )
        )
    );
    assert_eq!(
        on_a_taken_id.inputs(),
        id_input("55555555-5555-5555-5555-555555555552")
    );
    assert_eq!(
        [&unreached, &unread].map(|reply| (reply.status, reply.main(), reply.inputs())),
        [&unreached, &unread].map(|_| {
            (
                StatusCode::BAD_GATEWAY,
                form_text(
                    &["the broker at http://broker.test/ can't be reached: connection refused"],
                    red_bicycle,
                ),
                id_input("55555555-5555-5555-5555-555555555552").to_vec(),
            )
        })
    );
    assert_eq!(
        (rebound.status, rebound.main()),
        (
            StatusCode::MISDIRECTED_REQUEST,
            vec![
                "The UI isn't served at this address".to_string(),
                "rebind.attacker.test:7701 isn't one of its origins, which UI_ORIGINS lists: http://127.0.0.1:7701".to_string(),
            ]
        )
    );

    let publish = |id: &str, until: &str| {
        format!(r#"publish {id} until {until}: {{"want": "Red bicycle",  "max_price":1.50e3}}"#)
    };
    assert_eq!(
        broker.asked(),
        [
            publish(
                "55555555-5555-5555-5555-555555555551",
                "2026-01-01 11:00:00.0 +00:00:00"
            ),
            publish(
                "55555555-5555-5555-5555-555555555551",
                "2026-01-02 10:00:00.0 +00:00:00"
            ),
            "order 55555555-5555-5555-5555-555555555551".to_string(),
            publish(
                "11111111-1111-1111-1111-111111111111",
                "2026-01-01 11:00:00.0 +00:00:00"
            ),
            "order 11111111-1111-1111-1111-111111111111".to_string(),
            publish(
                "55555555-5555-5555-5555-555555555552",
                "2026-01-01 11:00:00.0 +00:00:00"
            ),
            publish(
                "55555555-5555-5555-5555-555555555552",
                "2026-01-01 11:00:00.0 +00:00:00"
            ),
            "order 55555555-5555-5555-5555-555555555552".to_string(),
        ]
    );
}

#[tokio::test]
async fn cancels_only_the_uis_own_active_orders() {
    let own = OrderOf {
        id: uuid!("11111111-1111-1111-1111-111111111111"),
        seeker: "ui-seeker",
        series: None,
        published_at: datetime!(2026-01-01 10:00 UTC),
        active_until: datetime!(2026-01-01 12:00 UTC),
        content: r#"{"want":"Red bicycle"}"#,
        end: None,
    };
    let someone_elses = OrderOf {
        id: uuid!("22222222-2222-2222-2222-222222222222"),
        seeker: "manual-seeker",
        ..own
    };
    let broker = Arc::new(FakeBroker::with_orders(
        vec![own.build(), someone_elses.build()],
        vec![],
        vec![],
    ));

    let own_page = get(
        broker.clone(),
        "/orders/11111111-1111-1111-1111-111111111111",
    )
    .await;
    let someone_elses_page = get(
        broker.clone(),
        "/orders/22222222-2222-2222-2222-222222222222",
    )
    .await;
    let cancelled = post(
        broker.clone(),
        "/orders/11111111-1111-1111-1111-111111111111/cancel",
        "http://127.0.0.1:7701",
        &[],
    )
    .await;
    broker.fail_next(BrokerError::Refused {
        status: StatusCode::FORBIDDEN,
        code: "not_owner".to_string(),
        message: "order 22222222 is manual-seeker's".to_string(),
    });
    let refused = post(
        broker.clone(),
        "/orders/22222222-2222-2222-2222-222222222222/cancel",
        "http://127.0.0.1:7701",
        &[],
    )
    .await;

    assert_eq!(
        own_page.actions(),
        ["/orders/11111111-1111-1111-1111-111111111111/cancel"]
    );
    assert_eq!(someone_elses_page.actions(), Vec::<String>::new());
    assert_eq!(
        (
            cancelled.status,
            cancelled.headers["location"].to_str().unwrap()
        ),
        (
            StatusCode::SEE_OTHER,
            "/orders/11111111-1111-1111-1111-111111111111"
        )
    );
    assert_eq!(
        (refused.status, refused.main()),
        (
            StatusCode::BAD_GATEWAY,
            vec![
                "The broker refused to cancel this order".to_string(),
                "not_owner: order 22222222 is manual-seeker's".to_string(),
            ]
        )
    );
    assert_eq!(
        broker.asked(),
        [
            "order 11111111-1111-1111-1111-111111111111",
            "slots of 11111111-1111-1111-1111-111111111111 offset=0 limit=1",
            "order 22222222-2222-2222-2222-222222222222",
            "slots of 22222222-2222-2222-2222-222222222222 offset=0 limit=1",
            "cancel 11111111-1111-1111-1111-111111111111",
            "cancel 22222222-2222-2222-2222-222222222222",
        ]
    );
}
