use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::PgPool;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn health_answers_with_the_version(pool: PgPool) {
    let broker = TestBroker::new(pool).await;

    let health = broker.send(Method::GET, "/health", "nobody", None).await;

    assert_eq!(
        health,
        (
            StatusCode::OK,
            json!({ "version": env!("CARGO_PKG_VERSION") })
        )
    );
}
