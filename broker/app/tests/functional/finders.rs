use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_finder_registers_changes_leaves_and_comes_back(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let cars = json!({ "title": "Cars in Dubai" });
    let sofas = json!({ "title": "Sofas in Dubai", "description": "Big sofas" });
    let sofas_with_broker_fields =
        json!({ "title": "Sofas in Dubai", "description": "Big sofas", "state": "unregistered" });

    let registered = broker
        .send(
            Method::PUT,
            "/finders/me",
            "jane-finder",
            Some(cars.clone()),
        )
        .await;
    let repeated = broker.send(Method::PUT, "/finders/me", "jane-finder", Some(cars)).await;
    let changed = broker
        .send(
            Method::PUT,
            "/finders/me",
            "jane-finder",
            Some(sofas_with_broker_fields),
        )
        .await;
    let left = broker.send(Method::DELETE, "/finders/me", "jane-finder", None).await;
    let left_again = broker.send(Method::DELETE, "/finders/me", "jane-finder", None).await;
    let returned = broker.send(Method::PUT, "/finders/me", "jane-finder", Some(sofas)).await;

    let jane = |title: &str, description: Value, state: &str| {
        json!({
            "id": "jane-finder",
            "title": title,
            "description": description,
            "registered_at": "2026-01-01T09:00:00.000Z",
            "state": state
        })
    };
    let jane_with_cars = jane("Cars in Dubai", Value::Null, "registered");
    let jane_with_sofas = jane("Sofas in Dubai", json!("Big sofas"), "registered");
    let jane_gone = jane("Sofas in Dubai", json!("Big sofas"), "unregistered");
    assert_eq!(
        [registered, repeated, changed, left, left_again, returned],
        [
            (
                StatusCode::OK,
                json!({ "finder": jane_with_cars, "active_offers": [], "events_seq": 1 })
            ),
            (
                StatusCode::OK,
                json!({ "finder": jane_with_cars, "active_offers": [], "events_seq": 1 })
            ),
            (
                StatusCode::OK,
                json!({ "finder": jane_with_sofas, "active_offers": [], "events_seq": 2 })
            ),
            (StatusCode::NO_CONTENT, Value::Null),
            (StatusCode::NO_CONTENT, Value::Null),
            (
                StatusCode::OK,
                json!({ "finder": jane_with_sofas, "active_offers": [], "events_seq": 4 })
            ),
        ]
    );

    let listed = broker
        .send(
            Method::GET,
            "/finders?state=registered",
            "john-seeker",
            None,
        )
        .await;
    let fetched = broker.send(Method::GET, "/finders/jane-finder", "john-seeker", None).await;
    let log = broker.send(Method::GET, "/events", "john-seeker", None).await;

    assert_eq!(
        listed,
        (
            StatusCode::OK,
            json!({ "items": [jane_with_sofas], "offset": 0, "limit": 50, "total": 1, "events_seq": 4 })
        )
    );
    assert_eq!(
        fetched,
        (
            StatusCode::OK,
            json!({ "finder": jane_with_sofas, "active_offers": [], "events_seq": 4 })
        )
    );
    assert_eq!(
        log,
        (
            StatusCode::OK,
            json!({
                "events": [
                    { "seq": 1, "type": "finder.registered", "at": "2026-01-01T09:00:00.000Z", "data": jane_with_cars },
                    { "seq": 2, "type": "finder.registered", "at": "2026-01-01T09:00:00.000Z", "data": jane_with_sofas },
                    { "seq": 3, "type": "finder.unregistered", "at": "2026-01-01T09:00:00.000Z", "data": jane_gone },
                    { "seq": 4, "type": "finder.registered", "at": "2026-01-01T09:00:00.000Z", "data": jane_with_sofas },
                ],
                "next_after": 4,
                "log_id": "11111111-1111-4111-8111-111111111111"
            })
        )
    );
}
