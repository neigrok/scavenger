use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use broker::Broker;
use broker_actions::store::Clock;
use broker_api::{Clients, Token, WireEvents};
use broker_domain::client::{Client, ClientId, Role};
use broker_store::Database;
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::datetime;
use tower::ServiceExt;

struct FixedClock(OffsetDateTime);

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        self.0
    }
}

pub struct TestBroker {
    router: Router,
}

impl TestBroker {
    pub async fn new(pool: PgPool) -> Self {
        sqlx::query("UPDATE event_log SET id = '11111111-1111-4111-8111-111111111111'")
            .execute(&pool)
            .await
            .unwrap();

        let clock = Arc::new(FixedClock(datetime!(2026-01-01 9:00 UTC)));
        let database = Database::new(pool, clock, Arc::new(WireEvents)).await.unwrap();

        let clients = Clients::new(vec![
            (
                Token::new("john-seeker-token-000000000000000000".to_string()),
                Client::new(ClientId::new("john-seeker".to_string()), Role::Seeker),
            ),
            (
                Token::new("jane-finder-token-000000000000000000".to_string()),
                Client::new(ClientId::new("jane-finder".to_string()), Role::Finder),
            ),
        ])
        .unwrap();

        Self {
            router: Broker::new(database, clients).router(),
        }
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        client: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder().method(method).uri(path).header(
            "Authorization",
            format!("Bearer {client}-token-000000000000000000"),
        );
        let request = match body {
            Some(body) => request
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        };

        let response = self.router.clone().oneshot(request.unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

        (status, body)
    }
}
