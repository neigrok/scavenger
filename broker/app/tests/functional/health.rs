use axum::body::Body;
use axum::http::{Request, StatusCode};
use broker::{Broker, Config};
use broker_store::Database;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn health_answers_with_the_version(pool: PgPool) {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        database_url: String::new(),
    };
    let broker = Broker::new(config, Database::new(pool));

    let request = Request::get("/health").body(Body::empty()).unwrap();
    let response = broker.router().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body, json!({ "version": env!("CARGO_PKG_VERSION") }));
}
