use std::sync::Arc;

use axum::http::StatusCode;
use time::macros::datetime;
use ui::{
    Answer, ClientId, Envelope, FileName, Offer, OrderEnd, OrderId, Seq, Slot, SlotEnd, StoredFile,
};
use uuid::uuid;

use crate::harness::{FakeBroker, OrderOf, get};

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

    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(
        listed.main(),
        [
            "Orders",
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
            Answer::Yes,
            None,
            offered_at,
            Some(datetime!(2026-01-01 10:01 UTC)),
            1,
            1,
        ),
        Offer::new(
            finder("finder-two"),
            Answer::No,
            Some("Only sells cars".to_string()),
            offered_at,
            Some(datetime!(2026-01-01 10:02 UTC)),
            0,
            0,
        ),
        Offer::new(
            finder("finder-three"),
            Answer::None,
            None,
            offered_at,
            None,
            0,
            0,
        ),
    ];

    let file = |name: &str, media_type: &str| {
        StoredFile::new(
            FileName::new(name.to_string()).unwrap(),
            media_type.to_string(),
            2048,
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
            "Content",
            "{\"want\": \"Red bicycle\",  \"max_price\":1.50e3,\n \"colour\":\"red\"}",
            "Offers",
            "1 yes · 1 no · 1 unanswered — findings: 1, slots open: 1",
            "Finder",
            "Answer",
            "Reason",
            "Offered",
            "Answered",
            "Findings",
            "Slots open",
            "finder-one",
            "yes",
            "2026-01-01 10:00:00 UTC",
            "2026-01-01 10:01:00 UTC",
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
            "slots of 11111111-1111-1111-1111-111111111111 offset=0 limit=1",
            "slots of 11111111-1111-1111-1111-111111111111 offset=0 limit=3",
        ]
    );
}
