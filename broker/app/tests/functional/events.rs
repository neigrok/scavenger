use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::PgPool;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn the_log_pages_by_cursor_filters_by_type_and_refuses_unknown_cursors(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let cars = json!({ "title": "Cars in Dubai" });
    broker.send(Method::PUT, "/finders/me", "jane-finder", Some(cars)).await;
    broker.send(Method::DELETE, "/finders/me", "jane-finder", None).await;

    let (_, first) = broker.send(Method::GET, "/events?limit=1", "john-seeker", None).await;
    let log_id = first["log_id"].as_str().unwrap().to_string();
    let other_log_id = "00000000-0000-4000-8000-000000000000";
    let unregistrations = format!("/events?after=0&types=finder.unregistered&log_id={log_id}");
    let (_, departures) = broker.send(Method::GET, &unregistrations, "john-seeker", None).await;
    let beyond_the_end = broker.send(Method::GET, "/events?after=9", "john-seeker", None).await;
    let other_log = format!("/events?log_id={other_log_id}");
    let from_another_log = broker.send(Method::GET, &other_log, "john-seeker", None).await;

    let seqs = |page: &serde_json::Value| {
        let events = page["events"].as_array().unwrap();
        let seqs: Vec<u64> = events.iter().map(|event| event["seq"].as_u64().unwrap()).collect();
        (seqs, page["next_after"].clone())
    };
    assert_eq!(seqs(&first), (vec![1], json!(1)));
    assert_eq!(seqs(&departures), (vec![2], json!(2)));
    assert_eq!(
        beyond_the_end,
        (
            StatusCode::CONFLICT,
            json!({
                "error": "cursor_unknown",
                "message": "the cursor 9 is beyond the end of the log, 2",
                "last_seq": 2,
                "log_id": log_id
            })
        )
    );
    assert_eq!(
        from_another_log,
        (
            StatusCode::CONFLICT,
            json!({
                "error": "cursor_unknown",
                "message": format!("log_id {other_log_id} belongs to another database: this log is {log_id}"),
                "last_seq": 2,
                "log_id": log_id
            })
        )
    );
}
