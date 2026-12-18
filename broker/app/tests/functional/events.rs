use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn the_log_pages_by_cursor_filters_by_type_and_refuses_unknown_cursors(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let cars = json!({ "title": "Cars in Dubai" });
    broker.send(Method::PUT, "/counterparties/me", "jane", Some(cars)).await;
    broker.send(Method::DELETE, "/counterparties/me", "jane", None).await;

    let first = broker.send(Method::GET, "/events?limit=1", "john", None).await;
    let departures = broker
        .send(
            Method::GET,
            "/events?after=0&types=counterparty.unregistered&log_id=11111111-1111-4111-8111-111111111111",
            "john",
            None,
        )
        .await;
    let beyond_the_end = broker.send(Method::GET, "/events?after=9", "john", None).await;
    let from_another_log = broker
        .send(
            Method::GET,
            "/events?log_id=22222222-2222-4222-8222-222222222222",
            "john",
            None,
        )
        .await;

    let page = |status: StatusCode, seq: u64, kind: &str, state: &str| {
        let counterparty = json!({
            "id": "jane",
            "title": "Cars in Dubai",
            "description": Value::Null,
            "registered_at": "2026-01-01T09:00:00.000Z",
            "state": state
        });
        let event = json!({ "seq": seq, "type": kind, "at": "2026-01-01T09:00:00.000Z", "data": counterparty });
        let body = json!({
            "events": [event],
            "next_after": seq,
            "log_id": "11111111-1111-4111-8111-111111111111"
        });
        (status, body)
    };
    let cursor_unknown = |message: &str| {
        let body = json!({
            "error": "cursor_unknown",
            "message": message,
            "last_seq": 2,
            "log_id": "11111111-1111-4111-8111-111111111111"
        });
        (StatusCode::CONFLICT, body)
    };
    assert_eq!(
        [first, departures, beyond_the_end, from_another_log],
        [
            page(StatusCode::OK, 1, "counterparty.registered", "registered"),
            page(
                StatusCode::OK,
                2,
                "counterparty.unregistered",
                "unregistered"
            ),
            cursor_unknown("the cursor 9 is beyond the end of the log, 2"),
            cursor_unknown(
                "log_id 22222222-2222-4222-8222-222222222222 belongs to another database: \
                 this log is 11111111-1111-4111-8111-111111111111"
            ),
        ]
    );
}
