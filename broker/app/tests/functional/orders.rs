use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::datetime;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn an_order_is_offered_answered_and_closed_by_the_clock(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    for counterparty in ["jane", "joe"] {
        let profile = json!({ "title": "Cars in Dubai" });
        broker
            .send(
                Method::PUT,
                "/counterparties/me",
                counterparty,
                Some(profile),
            )
            .await;
    }

    let sent = r#"{"id": "A2B9C3D4-5E6F-4A1B-8C2D-3E4F5A6B7C8D", "active_until": "2026-01-01T12:00:00+02:00", "content": {"want": "Camry",  "price": 1.50e2}}"#;
    let resent = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "price": 150, "want": "Camry" },
        "state": "cancelled"
    });
    let changed = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "want": "Civic" }
    });
    let published = broker.send_text(Method::POST, "/orders", "john", Some(sent.to_string())).await;
    let repeated =
        broker.send_text(Method::POST, "/orders", "john", Some(resent.to_string())).await;
    let conflicting = broker.send(Method::POST, "/orders", "john", Some(changed)).await;

    let as_sent = concat!(
                r#"{"order":{"id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","owner":"john","#,
                r#""published_at":"2026-01-01T09:00:00.000Z","active_until":"2026-01-01T10:00:00.000Z","#,
                r#""content":{"want": "Camry",  "price": 1.50e2},"series":null,"serves":null,"state":"active","ended_at":null},"#,
                r#""offers":[{"order_id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","counterparty":"jane","#,
                r#""answer":"none","reason":null,"offered_at":"2026-01-01T09:00:00.000Z","answered_at":null,"looked_at":null,"missed":null,"#,
                r#""findings":0,"slots_open":0},"#,
                r#"{"order_id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","counterparty":"joe","#,
                r#""answer":"none","reason":null,"offered_at":"2026-01-01T09:00:00.000Z","answered_at":null,"looked_at":null,"missed":null,"#,
                r#""findings":0,"slots_open":0}],"#,
                r#""summary":{"answers":{"yes":0,"no":0,"none":2},"findings":0,"slots_open":0},"events_seq":3}"#
    )
    .to_string();
    assert_eq!(published, (StatusCode::CREATED, as_sent.clone()));
    assert_eq!(repeated, (StatusCode::OK, as_sent));
    assert_eq!(
        conflicting,
        (
            StatusCode::CONFLICT,
            json!({
                "error": "id_conflict",
                "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d was published with another body"
            })
        )
    );

    let order = "/orders/a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d";
    let answer = format!("{order}/answer");
    let yes = broker
        .send(
            Method::PUT,
            &answer,
            "jane",
            Some(json!({ "answer": "yes" })),
        )
        .await;
    let no = json!({ "answer": "no", "reason": "Sold out" });
    let no = broker.send(Method::PUT, &answer, "joe", Some(no)).await;
    let change_of_mind = json!({ "answer": "no", "reason": "Sold" });
    let change_of_mind = broker.send(Method::PUT, &answer, "jane", Some(change_of_mind)).await;

    let looked = format!("{order}/looked");
    let turned_away = json!({ "missed": "Turned away" });
    let jane_missed = broker.send(Method::POST, &looked, "jane", Some(turned_away)).await;
    let jane_looked = broker.send(Method::POST, &looked, "jane", None).await;
    let joe_looked = broker.send(Method::POST, &looked, "joe", None).await;

    let offer =
        |counterparty: &str, answer: &str, reason: Value, looked_at: Value, missed: Value| {
            json!({
                "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                "counterparty": counterparty,
                "answer": answer,
                "reason": reason,
                "offered_at": "2026-01-01T09:00:00.000Z",
                "answered_at": "2026-01-01T09:00:00.000Z",
                "looked_at": looked_at,
                "missed": missed,
                "findings": 0,
                "slots_open": 0
            })
        };
    let nine = json!("2026-01-01T09:00:00.000Z");
    let jane_yes = offer("jane", "yes", Value::Null, Value::Null, Value::Null);
    let jane_missing = offer(
        "jane",
        "yes",
        Value::Null,
        nine.clone(),
        json!("Turned away"),
    );
    let jane_through = offer("jane", "yes", Value::Null, nine, Value::Null);
    let joe_no = offer("joe", "no", json!("Sold out"), Value::Null, Value::Null);
    assert_eq!(
        [
            yes,
            no,
            change_of_mind,
            jane_missed,
            jane_looked,
            joe_looked
        ],
        [
            (
                StatusCode::OK,
                json!({ "offer": jane_yes, "events_seq": 4 })
            ),
            (StatusCode::OK, json!({ "offer": joe_no, "events_seq": 5 })),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "answer_final",
                    "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d was answered yes, and neither an answer nor its reason ever changes",
                    "answer": "yes",
                    "reason": Value::Null
                })
            ),
            (
                StatusCode::OK,
                json!({ "offer": jane_missing, "events_seq": 6 })
            ),
            (
                StatusCode::OK,
                json!({ "offer": jane_through, "events_seq": 7 })
            ),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "needs_yes",
                    "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d has no yes from this counterparty, and only a yes looks",
                    "answer": "no"
                })
            ),
        ]
    );

    broker.set_clock(datetime!(2026-01-01 10:30 UTC));
    let closed_by_the_clock = broker.send(Method::GET, order, "zoe", None).await;
    let late_cancel = broker.send(Method::POST, &format!("{order}/cancel"), "john", None).await;
    let late_repeat = broker
        .send(
            Method::PUT,
            &answer,
            "jane",
            Some(json!({ "answer": "yes" })),
        )
        .await;
    let expired = broker.send(Method::GET, "/orders?owner=john&state=expired", "zoe", None).await;
    let log = broker.send(Method::GET, "/events?after=3", "zoe", None).await;

    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "owner": "john",
        "published_at": "2026-01-01T09:00:00.000Z",
        "active_until": "2026-01-01T10:00:00.000Z",
        "content": serde_json::from_str::<Value>(r#"{"want": "Camry",  "price": 1.50e2}"#).unwrap(),
        "series": null,
        "serves": null,
        "state": "expired",
        "ended_at": "2026-01-01T10:00:00.000Z"
    });
    let summary =
        json!({ "answers": { "yes": 1, "no": 1, "none": 0 }, "findings": 0, "slots_open": 0 });
    assert_eq!(
        closed_by_the_clock,
        (
            StatusCode::OK,
            json!({ "order": camry, "offers": [jane_through, joe_no], "summary": summary, "events_seq": 7 })
        )
    );
    assert_eq!(
        late_cancel,
        (
            StatusCode::CONFLICT,
            json!({
                "error": "order_not_active",
                "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is expired and can't be cancelled",
                "state": "expired"
            })
        )
    );
    assert_eq!(
        late_repeat,
        (
            StatusCode::OK,
            json!({ "offer": jane_through, "events_seq": 8 })
        )
    );
    assert_eq!(
        expired,
        (
            StatusCode::OK,
            json!({ "items": [camry], "offset": 0, "limit": 50, "total": 1, "events_seq": 8 })
        )
    );
    assert_eq!(
        log,
        (
            StatusCode::OK,
            json!({
                "events": [
                    { "seq": 4, "type": "offer.answered", "at": "2026-01-01T09:00:00.000Z", "data": jane_yes },
                    { "seq": 5, "type": "offer.answered", "at": "2026-01-01T09:00:00.000Z", "data": joe_no },
                    { "seq": 6, "type": "offer.looked", "at": "2026-01-01T09:00:00.000Z", "data": jane_missing },
                    { "seq": 7, "type": "offer.looked", "at": "2026-01-01T09:00:00.000Z", "data": jane_through },
                    {
                        "seq": 8,
                        "type": "order.ended",
                        "at": "2026-01-01T10:30:00.000Z",
                        "data": {
                            "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                            "state": "expired",
                            "ended_at": "2026-01-01T10:00:00.000Z",
                            "summary": summary
                        }
                    }
                ],
                "next_after": 8,
                "log_id": "11111111-1111-4111-8111-111111111111"
            })
        )
    );
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_counterparty_that_registers_late_is_offered_each_active_order_once_but_never_its_own(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let cars = json!({ "title": "Cars in Dubai" });
    let order = |id: &str, active_until: &str| json!({ "id": id, "active_until": active_until, "content": { "want": "Camry" } });
    let first = "00000000-0000-4000-8000-00000000000a";
    let short = "00000000-0000-4000-8000-00000000000b";
    let later = "00000000-0000-4000-8000-00000000000c";

    broker
        .send(
            Method::PUT,
            "/counterparties/me",
            "jane",
            Some(cars.clone()),
        )
        .await;
    broker
        .send(
            Method::POST,
            "/orders",
            "john",
            Some(order(first, "2026-01-01T10:00:00Z")),
        )
        .await;
    broker
        .send(
            Method::POST,
            "/orders",
            "john",
            Some(order(short, "2026-01-01T09:30:00Z")),
        )
        .await;

    broker.set_clock(datetime!(2026-01-01 9:45 UTC));
    let registered =
        broker.send(Method::PUT, "/counterparties/me", "zoe", Some(cars.clone())).await;
    let registered_owner = broker
        .send(
            Method::PUT,
            "/counterparties/me",
            "john",
            Some(cars.clone()),
        )
        .await;

    broker
        .send(
            Method::POST,
            "/orders",
            "john",
            Some(order(later, "2026-01-01T11:00:00Z")),
        )
        .await;
    broker.send(Method::PUT, "/counterparties/me", "zoe", Some(cars)).await;
    broker.send(Method::DELETE, "/counterparties/me", "zoe", None).await;

    let answer = json!({ "answer": "yes" });
    let answered_after_leaving = broker
        .send(
            Method::PUT,
            &format!("/orders/{first}/answer"),
            "zoe",
            Some(answer),
        )
        .await;

    let fetched = broker.send(Method::GET, "/counterparties/zoe", "john", None).await;
    let (_, log) = broker.send(Method::GET, "/events?after=5", "zoe", None).await;

    let registration = |id: &str, state: &str| {
        json!({
            "id": id,
            "title": "Cars in Dubai",
            "description": Value::Null,
            "registered_at": "2026-01-01T09:45:00.000Z",
            "state": state
        })
    };
    assert_eq!(
        [registered, registered_owner],
        [
            (
                StatusCode::OK,
                json!({ "counterparty": registration("zoe", "registered"), "active_offers": [first], "events_seq": 5 })
            ),
            (
                StatusCode::OK,
                json!({ "counterparty": registration("john", "registered"), "active_offers": [], "events_seq": 6 })
            ),
        ]
    );

    let events = log["events"].as_array().unwrap();
    let audiences_since: Vec<(&str, &Value)> = events
        .iter()
        .filter(|event| event["type"] == "order.published")
        .map(|event| {
            let order = event["data"]["order"]["id"].as_str().unwrap();
            (order, &event["data"]["audience"])
        })
        .collect();
    assert_eq!(audiences_since, [(later, &json!(["jane", "zoe"]))]);
    assert_eq!(
        answered_after_leaving,
        (
            StatusCode::OK,
            json!({
                "offer": {
                    "order_id": first,
                    "counterparty": "zoe",
                    "answer": "yes",
                    "reason": Value::Null,
                    "offered_at": "2026-01-01T09:45:00.000Z",
                    "answered_at": "2026-01-01T09:45:00.000Z",
                    "looked_at": Value::Null,
                    "missed": Value::Null,
                    "findings": 0,
                    "slots_open": 0
                },
                "events_seq": 9
            })
        )
    );
    assert_eq!(
        fetched,
        (
            StatusCode::OK,
            json!({ "counterparty": registration("zoe", "unregistered"), "active_offers": [first, later], "events_seq": 9 })
        )
    );
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_counterparty_places_orders_serving_one_it_took_which_thread_under_it_until_that_one_ends(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let research = "00000000-0000-4000-8000-00000000000a";
    let tyres = "00000000-0000-4000-8000-00000000000b";
    let rims = "00000000-0000-4000-8000-00000000000c";
    let serving = |id: &str| {
        json!({
            "id": id,
            "active_until": "2026-01-01T09:30:00Z",
            "content": { "want": "Tyres" },
            "serves": research
        })
    };

    for counterparty in ["jane", "zoe"] {
        let profile = json!({ "title": "Everything in Dubai" });
        broker
            .send(
                Method::PUT,
                "/counterparties/me",
                counterparty,
                Some(profile),
            )
            .await;
    }

    let researched = json!({ "id": research, "active_until": "2026-01-01T10:00:00Z", "content": { "want": "A safe car" } });
    broker.send(Method::POST, "/orders", "john", Some(researched)).await;
    let yes = json!({ "answer": "yes" });
    broker
        .send(
            Method::PUT,
            &format!("/orders/{research}/answer"),
            "jane",
            Some(yes),
        )
        .await;

    let placed = broker.send(Method::POST, "/orders", "jane", Some(serving(tyres))).await;
    let by_another = broker.send(Method::POST, "/orders", "zoe", Some(serving(rims))).await;
    let (_, listed) = broker
        .send(
            Method::GET,
            &format!("/orders?serves={research}"),
            "john",
            None,
        )
        .await;
    let threads = broker.send(Method::GET, "/threads", "zoe", None).await;
    let tyres_thread =
        broker.send(Method::GET, &format!("/orders/{tyres}/thread"), "zoe", None).await;

    broker
        .send(
            Method::POST,
            &format!("/orders/{research}/cancel"),
            "john",
            None,
        )
        .await;
    let after_its_end = broker.send(Method::POST, "/orders", "jane", Some(serving(rims))).await;

    assert_eq!(
        placed,
        (
            StatusCode::CREATED,
            json!({
                "order": {
                    "id": tyres,
                    "owner": "jane",
                    "published_at": "2026-01-01T09:00:00.000Z",
                    "active_until": "2026-01-01T09:30:00.000Z",
                    "content": { "want": "Tyres" },
                    "series": Value::Null,
                    "serves": research,
                    "state": "active",
                    "ended_at": Value::Null
                },
                "offers": [{
                    "order_id": tyres,
                    "counterparty": "zoe",
                    "answer": "none",
                    "reason": Value::Null,
                    "offered_at": "2026-01-01T09:00:00.000Z",
                    "answered_at": Value::Null,
                    "looked_at": Value::Null,
                    "missed": Value::Null,
                    "findings": 0,
                    "slots_open": 0
                }],
                "summary": { "answers": { "yes": 0, "no": 0, "none": 1 }, "findings": 0, "slots_open": 0 },
                "events_seq": 5
            })
        )
    );
    assert_eq!(
        by_another,
        (
            StatusCode::CONFLICT,
            json!({
                "error": "needs_yes",
                "message": format!("order {research} has no yes from zoe, and an order serves only one its owner said yes to"),
                "answer": "none"
            })
        )
    );
    assert_eq!(
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|order| order["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [tyres]
    );

    let thread = json!({
        "order": {
            "id": research,
            "owner": "john",
            "published_at": "2026-01-01T09:00:00.000Z",
            "active_until": "2026-01-01T10:00:00.000Z",
            "content": { "want": "A safe car" },
            "series": Value::Null,
            "serves": Value::Null,
            "state": "active",
            "ended_at": Value::Null
        },
        "summary": { "answers": { "yes": 1, "no": 0, "none": 1 }, "findings": 0, "slots_open": 0 },
        "serving": [{
            "order": placed.1["order"],
            "summary": { "answers": { "yes": 0, "no": 0, "none": 1 }, "findings": 0, "slots_open": 0 },
            "serving": []
        }]
    });
    assert_eq!(
        threads,
        (
            StatusCode::OK,
            json!({ "items": [thread], "offset": 0, "limit": 50, "total": 1, "events_seq": 5 })
        )
    );
    assert_eq!(
        tyres_thread,
        (StatusCode::OK, json!({ "thread": thread, "events_seq": 5 }))
    );
    assert_eq!(
        after_its_end,
        (
            StatusCode::CONFLICT,
            json!({
                "error": "order_not_active",
                "message": format!("order {research} is cancelled, and nothing serves it any more"),
                "state": "cancelled"
            })
        )
    );
}
