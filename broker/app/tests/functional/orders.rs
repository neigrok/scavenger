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
    let repeated = broker.send(Method::POST, "/orders", "john-seeker", Some(resent)).await;
    let conflicting = broker.send(Method::POST, "/orders", "john-seeker", Some(changed)).await;

    assert_eq!(
        published,
        (
            StatusCode::CREATED,
            concat!(
                r#"{"order":{"id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","seeker":"john-seeker","#,
                r#""published_at":"2026-01-01T09:00:00.000Z","active_until":"2026-01-01T10:00:00.000Z","#,
                r#""content":{"want": "Camry",  "price": 1.50e2},"state":"active","ended_at":null},"#,
                r#""offers":[{"order_id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","finder":"jane-finder","#,
                r#""answer":"none","reason":null,"offered_at":"2026-01-01T09:00:00.000Z","answered_at":null},"#,
                r#"{"order_id":"a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d","finder":"joe-finder","#,
                r#""answer":"none","reason":null,"offered_at":"2026-01-01T09:00:00.000Z","answered_at":null}],"#,
                r#""summary":{"answers":{"yes":0,"no":0,"none":2}},"events_seq":3}"#
            )
            .to_string()
        )
    );
    assert_eq!(repeated.0, StatusCode::OK);
    assert_eq!(repeated.1["events_seq"], json!(3));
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
    let bare_no = broker
        .send(
            Method::PUT,
            &answer,
            "joe-finder",
            Some(json!({ "answer": "no" })),
        )
        .await;
    let no = json!({ "answer": "no", "reason": "Sold out" });
    let no = broker.send(Method::PUT, &answer, "joe-finder", Some(no)).await;
    let change_of_mind = json!({ "answer": "no", "reason": "Sold" });
    let change_of_mind =
        broker.send(Method::PUT, &answer, "jane-finder", Some(change_of_mind)).await;
    let stranger = broker
        .send(
            Method::PUT,
            &answer,
            "zoe-finder",
            Some(json!({ "answer": "yes" })),
        )
        .await;
    let not_owner = broker
        .send(
            Method::POST,
            &format!("{order}/cancel"),
            "mary-seeker",
            None,
        )
        .await;

    let offer = |finder: &str, answer: &str, reason: Value, answered_at: Value| {
        json!({
            "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
            "finder": finder,
            "answer": answer,
            "reason": reason,
            "offered_at": "2026-01-01T09:00:00.000Z",
            "answered_at": answered_at
        })
    };
    let jane_yes = offer(
        "jane-finder",
        "yes",
        Value::Null,
        json!("2026-01-01T09:00:00.000Z"),
    );
    let joe_no = offer(
        "joe-finder",
        "no",
        json!("Sold out"),
        json!("2026-01-01T09:00:00.000Z"),
    );
    assert_eq!(
        [yes, bare_no, no, change_of_mind, stranger, not_owner],
        [
            (
                StatusCode::OK,
                json!({ "offer": jane_yes, "events_seq": 4 })
            ),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({ "error": "invalid", "message": "a no needs a reason" })
            ),
            (StatusCode::OK, json!({ "offer": joe_no, "events_seq": 5 })),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "answer_final",
                    "message": "the answer to order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is yes, and an answer never changes",
                    "answer": "yes"
                })
            ),
            (
                StatusCode::FORBIDDEN,
                json!({
                    "error": "not_in_audience",
                    "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d isn't offered to zoe-finder"
                })
            ),
            (
                StatusCode::FORBIDDEN,
                json!({
                    "error": "not_owner",
                    "message": "order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d belongs to john-seeker"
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
        "state": "expired",
        "ended_at": "2026-01-01T10:00:00.000Z"
    });
    let summary = json!({ "answers": { "yes": 1, "no": 1, "none": 0 } });
    assert_eq!(
        closed_by_the_clock,
        (
            StatusCode::OK,
            json!({ "order": camry, "offers": [jane_yes, joe_no], "summary": summary, "events_seq": 5 })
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
            json!({ "offer": jane_yes, "events_seq": 6 })
        )
    );
    assert_eq!(
        expired,
        (
            StatusCode::OK,
            json!({ "items": [camry], "offset": 0, "limit": 50, "events_seq": 6 })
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
                    {
                        "seq": 6,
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
                "next_after": 6,
                "log_id": "11111111-1111-4111-8111-111111111111"
            })
        )
    );
}
