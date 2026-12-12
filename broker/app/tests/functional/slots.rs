use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::datetime;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn finders_that_said_yes_reserve_numbers_from_one_counter_until_the_order_closes(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let order = "/orders/a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d";
    let slots = format!("{order}/slots");
    let reservation = |id: &str, count: u32| json!({ "id": id, "count": count });
    let jane_reservation = "00000000-0000-4000-8000-0000000000aa";
    let joe_reservation = "00000000-0000-4000-8000-0000000000bb";

    for finder in ["jane-finder", "joe-finder"] {
        let profile = json!({ "title": "Cars in Dubai" });
        broker.send(Method::PUT, "/finders/me", finder, Some(profile)).await;
    }
    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "want": "Camry" }
    });
    broker.send(Method::POST, "/orders", "john-seeker", Some(camry)).await;
    for finder in ["jane-finder", "joe-finder"] {
        let yes = json!({ "answer": "yes" });
        broker.send(Method::PUT, &format!("{order}/answer"), finder, Some(yes)).await;
    }

    let jane_reserved = broker
        .send(
            Method::POST,
            &slots,
            "jane-finder",
            Some(reservation(jane_reservation, 2)),
        )
        .await;
    let joe_reserved = broker
        .send(
            Method::POST,
            &slots,
            "joe-finder",
            Some(reservation(joe_reservation, 1)),
        )
        .await;
    let jane_repeated = broker
        .send(
            Method::POST,
            &slots,
            "jane-finder",
            Some(reservation(jane_reservation, 2)),
        )
        .await;
    let (_, while_open) = broker.send(Method::GET, order, "john-seeker", None).await;

    broker.set_clock(datetime!(2026-01-01 9:30 UTC));
    broker
        .send(
            Method::POST,
            &format!("{order}/cancel"),
            "john-seeker",
            None,
        )
        .await;
    let (_, closed) = broker.send(Method::GET, order, "john-seeker", None).await;
    let (_, log) = broker.send(Method::GET, "/events?after=5", "john-seeker", None).await;

    assert_eq!(
        [jane_reserved, joe_reserved, jane_repeated],
        [
            (
                StatusCode::CREATED,
                json!({ "numbers": [1, 2], "events_seq": 6 })
            ),
            (
                StatusCode::CREATED,
                json!({ "numbers": [3], "events_seq": 7 })
            ),
            (
                StatusCode::OK,
                json!({ "numbers": [1, 2], "events_seq": 7 })
            ),
        ]
    );

    let slots_open = |body: &Value| {
        let by_finder: Vec<(String, Value)> = body["offers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|offer| {
                (
                    offer["finder"].as_str().unwrap().to_string(),
                    offer["slots_open"].clone(),
                )
            })
            .collect();
        (by_finder, body["summary"]["slots_open"].clone())
    };
    assert_eq!(
        slots_open(&while_open),
        (
            vec![
                ("jane-finder".to_string(), json!(2)),
                ("joe-finder".to_string(), json!(1))
            ],
            json!(3)
        )
    );
    assert_eq!(
        slots_open(&closed),
        (
            vec![
                ("jane-finder".to_string(), json!(0)),
                ("joe-finder".to_string(), json!(0))
            ],
            json!(0)
        )
    );

    let events: Vec<(Value, Value)> = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| (event["type"].clone(), event["data"].clone()))
        .collect();
    assert_eq!(
        events,
        [
            (
                json!("slots.reserved"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "finder": "jane-finder",
                    "reservation": jane_reservation,
                    "numbers": [1, 2]
                })
            ),
            (
                json!("slots.reserved"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "finder": "joe-finder",
                    "reservation": joe_reservation,
                    "numbers": [3]
                })
            ),
            (
                json!("order.ended"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "state": "cancelled",
                    "ended_at": "2026-01-01T09:30:00.000Z",
                    "summary": {
                        "answers": { "yes": 2, "no": 0, "none": 0 },
                        "findings": 0,
                        "slots_open": 0
                    }
                })
            ),
        ]
    );
}
