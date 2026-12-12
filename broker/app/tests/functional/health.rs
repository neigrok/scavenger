use axum::body::Body;
use axum::http::{Request, StatusCode};
use broker::Broker;
use broker_api::Clients;
use broker_store::Database;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn health_answers_with_the_version(pool: PgPool) {
    let broker = Broker::new(Database::new(pool), Clients::new(vec![]).unwrap());

    let request = Request::get("/health").body(Body::empty()).unwrap();
    let response = broker.router().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body, json!({ "version": env!("CARGO_PKG_VERSION") }));
}
