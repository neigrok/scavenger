use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode};
use broker::Broker;
use broker_actions::schedules::run_due_schedules::RunDueSchedules;
use broker_actions::store::Clock;
use broker_api::{Clients, Token, WireEvents};
use broker_domain::client::{Client, ClientId, Role};
use broker_files::{LocalFiles, VolumeFreeSpace};
use broker_store::Database;
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::mpsc;
use tower::ServiceExt;

struct SteppedClock(Mutex<OffsetDateTime>);

impl Clock for SteppedClock {
    fn now(&self) -> OffsetDateTime {
        *self.0.lock().unwrap()
    }
}

pub fn streamed_body() -> (mpsc::Sender<Bytes>, Body) {
    let (chunks, received) = mpsc::channel::<Bytes>(1);
    let body = Body::from_stream(futures_util::stream::unfold(
        received,
        |mut received| async {
            let chunk = received.recv().await?;
            Some((Ok::<Bytes, std::io::Error>(chunk), received))
        },
    ));

    (chunks, body)
}

pub struct TestBroker {
    router: Router,
    database: Arc<Database>,
    clock: Arc<SteppedClock>,
    files: tempfile::TempDir,
}

impl TestBroker {
    pub async fn new(pool: PgPool) -> Self {
        sqlx::query("UPDATE event_log SET id = '11111111-1111-4111-8111-111111111111'")
            .execute(&pool)
            .await
            .unwrap();

        let clock = Arc::new(SteppedClock(Mutex::new(datetime!(2026-01-01 9:00 UTC))));
        let database = Database::new(pool, clock.clone(), Arc::new(WireEvents)).await.unwrap();
        let database = Arc::new(database);

        let clients = [
            ("john-seeker", Role::Seeker),
            ("mary-seeker", Role::Seeker),
            ("jane-finder", Role::Finder),
            ("joe-finder", Role::Finder),
            ("zoe-finder", Role::Finder),
        ]
        .map(|(id, role)| {
            let token = Token::new(format!("{id}-token-000000000000000000"));
            (token, Client::new(ClientId::new(id.to_string()), role))
        });

        let folder = tempfile::tempdir().unwrap();
        let files = LocalFiles::new(folder.path().to_path_buf(), 0, Arc::new(VolumeFreeSpace))
            .await
            .unwrap();
        let clients = Clients::new(Vec::from(clients)).unwrap();

        Self {
            router: Broker::new(database.clone(), Arc::new(files), clients).router(),
            database,
            clock,
            files: folder,
        }
    }

    pub fn set_clock(&self, now: OffsetDateTime) {
        *self.clock.0.lock().unwrap() = now;
    }

    pub async fn run_due_schedules(&self) {
        RunDueSchedules::new(&*self.database).run().await.unwrap();
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        client: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, text) =
            self.send_text(method, path, client, body.map(|body| body.to_string())).await;

        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    pub async fn upload(
        &self,
        path: &str,
        client: &str,
        media_type: Option<&str>,
        body: Body,
    ) -> (StatusCode, Value) {
        let request = Request::builder().method(Method::PUT).uri(path).header(
            "Authorization",
            format!("Bearer {client}-token-000000000000000000"),
        );
        let request = match media_type {
            Some(media_type) => request.header("Content-Type", media_type),
            None => request,
        };

        let response = self.router.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();

        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn download(
        &self,
        path: &str,
        client: &str,
    ) -> (StatusCode, Vec<(String, String)>, String) {
        let request = Request::builder()
            .method(Method::GET)
            .uri(path)
            .header(
                "Authorization",
                format!("Bearer {client}-token-000000000000000000"),
            )
            .body(Body::empty())
            .unwrap();

        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let mut headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_string()))
            .collect();
        headers.sort();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();

        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    pub fn stored_files(&self) -> Vec<String> {
        let mut folders = vec![self.files.path().to_path_buf()];
        let mut contents = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    contents.push(std::fs::read_to_string(path).unwrap());
                }
            }
        }

        contents.sort();
        contents
    }

    pub async fn send_text(
        &self,
        method: Method,
        path: &str,
        client: &str,
        body: Option<String>,
    ) -> (StatusCode, String) {
        let request = Request::builder().method(method).uri(path).header(
            "Authorization",
            format!("Bearer {client}-token-000000000000000000"),
        );
        let request = match body {
            Some(body) => request.header("Content-Type", "application/json").body(Body::from(body)),
            None => request.body(Body::empty()),
        };

        let response = self.router.clone().oneshot(request.unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();

        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }
}
