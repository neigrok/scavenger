use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::datetime;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn an_order_is_offered_answered_and_closed_by_the_clock(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    for finder in ["jane-finder", "joe-finder"] {
        let profile = json!({ "title": "Cars in Dubai" });
        broker.send(Method::PUT, "/finders/me", finder, Some(profile)).await;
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
    let published = broker
        .send_text(
            Method::POST,
            "/orders",
            "john-seeker",
            Some(sent.to_string()),
        )
        .await;
    let repeated = broker
        .send_text(
            Method::POST,
            "/orders",
            "john-seeker",
            Some(resent.to_string()),
        )
        .await;
    let conflicting = broker.send(Method::POST, "/orders", "john-seeker", Some(changed)).await;

    let as_sent = concat!(
                r#"{"order":{"id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","seeker":"john-seeker","#,
                r#""published_at":"2026-01-01T09:00:00.000Z","active_until":"2026-01-01T10:00:00.000Z","#,
                r#""content":{"want": "Camry",  "price": 1.50e2},"series":null,"state":"active","ended_at":null},"#,
                r#""offers":[{"order_id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","finder":"jane-finder","#,
                r#""answer":"none","reason":null,"offered_at":"2026-01-01T09:00:00.000Z","answered_at":null,"looked_at":null,"missed":null,"#,
                r#""findings":0,"slots_open":0},"#,
                r#"{"order_id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","finder":"joe-finder","#,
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
            "jane-finder",
            Some(json!({ "answer": "yes" })),
        )
        .await;
    let no = json!({ "answer": "no", "reason": "Sold out" });
    let no = broker.send(Method::PUT, &answer, "joe-finder", Some(no)).await;
    let change_of_mind = json!({ "answer": "no", "reason": "Sold" });
    let change_of_mind =
        broker.send(Method::PUT, &answer, "jane-finder", Some(change_of_mind)).await;

    let looked = format!("{order}/looked");
    let turned_away = json!({ "missed": "Turned away" });
    let jane_missed = broker.send(Method::POST, &looked, "jane-finder", Some(turned_away)).await;
    let jane_looked = broker.send(Method::POST, &looked, "jane-finder", None).await;
    let joe_looked = broker.send(Method::POST, &looked, "joe-finder", None).await;

    let offer = |finder: &str, answer: &str, reason: Value, looked_at: Value, missed: Value| {
        json!({
            "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
            "finder": finder,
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
    let jane_yes = offer("jane-finder", "yes", Value::Null, Value::Null, Value::Null);
    let jane_missing = offer(
        "jane-finder",
        "yes",
        Value::Null,
        nine.clone(),
        json!("Turned away"),
    );
    let jane_through = offer("jane-finder", "yes", Value::Null, nine, Value::Null);
    let joe_no = offer(
        "joe-finder",
        "no",
        json!("Sold out"),
        Value::Null,
        Value::Null,
    );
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
                    "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d has no yes from this finder, and only a yes looks",
                    "answer": "no"
                })
            ),
        ]
    );

    broker.set_clock(datetime!(2026-01-01 10:30 UTC));
    let closed_by_the_clock = broker.send(Method::GET, order, "zoe-finder", None).await;
    let late_cancel = broker
        .send(
            Method::POST,
            &format!("{order}/cancel"),
            "john-seeker",
            None,
        )
        .await;
    let late_repeat = broker
        .send(
            Method::PUT,
            &answer,
            "jane-finder",
            Some(json!({ "answer": "yes" })),
        )
        .await;
    let expired = broker
        .send(
            Method::GET,
            "/orders?seeker=john-seeker&state=expired",
            "zoe-finder",
            None,
        )
        .await;
    let log = broker.send(Method::GET, "/events?after=3", "zoe-finder", None).await;

    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "seeker": "john-seeker",
        "published_at": "2026-01-01T09:00:00.000Z",
        "active_until": "2026-01-01T10:00:00.000Z",
        "content": serde_json::from_str::<Value>(r#"{"want": "Camry",  "price": 1.50e2}"#).unwrap(),
        "series": null,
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
async fn a_finder_that_registers_late_is_offered_each_active_order_once(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let cars = json!({ "title": "Cars in Dubai" });
    let order = |id: &str, active_until: &str| json!({ "id": id, "active_until": active_until, "content": { "want": "Camry" } });
    let first = "00000000-0000-4000-8000-00000000000a";
    let short = "00000000-0000-4000-8000-00000000000b";
    let later = "00000000-0000-4000-8000-00000000000c";

    broker
        .send(
            Method::PUT,
            "/finders/me",
            "jane-finder",
            Some(cars.clone()),
        )
        .await;
    broker
        .send(
            Method::POST,
            "/orders",
            "john-seeker",
            Some(order(first, "2026-01-01T10:00:00Z")),
        )
        .await;
    broker
        .send(
            Method::POST,
            "/orders",
            "john-seeker",
            Some(order(short, "2026-01-01T09:30:00Z")),
        )
        .await;

    broker.set_clock(datetime!(2026-01-01 9:45 UTC));
    let registered =
        broker.send(Method::PUT, "/finders/me", "zoe-finder", Some(cars.clone())).await;

    broker
        .send(
            Method::POST,
            "/orders",
            "john-seeker",
            Some(order(later, "2026-01-01T11:00:00Z")),
        )
        .await;
    broker.send(Method::PUT, "/finders/me", "zoe-finder", Some(cars)).await;
    broker.send(Method::DELETE, "/finders/me", "zoe-finder", None).await;

    let answer = json!({ "answer": "yes" });
    let answered_after_leaving = broker
        .send(
            Method::PUT,
            &format!("/orders/{first}/answer"),
            "zoe-finder",
            Some(answer),
        )
        .await;

    let fetched = broker.send(Method::GET, "/finders/zoe-finder", "john-seeker", None).await;
    let (_, log) = broker.send(Method::GET, "/events?after=5", "zoe-finder", None).await;

    let zoe = |state: &str| {
        json!({
            "id": "zoe-finder",
            "title": "Cars in Dubai",
            "description": Value::Null,
            "registered_at": "2026-01-01T09:45:00.000Z",
            "state": state
        })
    };
    assert_eq!(
        registered,
        (
            StatusCode::OK,
            json!({ "finder": zoe("registered"), "active_offers": [first], "events_seq": 5 })
        )
    );
    let events = log["events"].as_array().unwrap();
    let offered_to_zoe_since: Vec<&str> = events
        .iter()
        .filter(|event| {
            event["data"]["audience"]
                .as_array()
                .is_some_and(|audience| audience.contains(&json!("zoe-finder")))
        })
        .map(|event| event["data"]["order"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(offered_to_zoe_since, [later]);
    assert_eq!(
        answered_after_leaving,
        (
            StatusCode::OK,
            json!({
                "offer": {
                    "order_id": first,
                    "finder": "zoe-finder",
                    "answer": "yes",
                    "reason": Value::Null,
                    "offered_at": "2026-01-01T09:45:00.000Z",
                    "answered_at": "2026-01-01T09:45:00.000Z",
                    "looked_at": Value::Null,
                    "missed": Value::Null,
                    "findings": 0,
                    "slots_open": 0
                },
                "events_seq": 8
            })
        )
    );
    assert_eq!(
        fetched,
        (
            StatusCode::OK,
            json!({ "finder": zoe("unregistered"), "active_offers": [first, later], "events_seq": 8 })
        )
    );
}
