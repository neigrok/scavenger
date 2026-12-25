use std::sync::Arc;
use std::time::Duration;

use axum::extract::{FromRequest, Multipart, Path, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

#[derive(Default)]
struct Chat {
    updates: Vec<Value>,
    said: Vec<String>,
}

// Telegram as far as one bot sees it: it gives out what happened, and numbers what is said from 501 on
pub struct FakeTelegram {
    address: String,
    chat: Arc<Mutex<Chat>>,
}

impl FakeTelegram {
    pub async fn start() -> Self {
        let chat = Arc::new(Mutex::new(Chat::default()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let router =
            Router::new().route("/bot1:real/{method}", post(answer)).with_state(Arc::clone(&chat));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        Self { address, chat }
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub async fn happen(&self, update: Value) {
        self.chat.lock().await.updates.push(update);
    }

    pub async fn said(&self) -> Vec<String> {
        self.chat.lock().await.said.clone()
    }
}

async fn answer(
    State(chat): State<Arc<Mutex<Chat>>>,
    Path(method): Path<String>,
    request: Request,
) -> Json<Value> {
    if method == "getUpdates" {
        let Json(asked) = Json::<Value>::from_request(request, &()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let chat = chat.lock().await;
        let offset = asked["offset"].as_i64().unwrap();
        let new = chat.updates.iter().filter(|one| one["update_id"].as_i64().unwrap() >= offset);

        return Json(json!({"ok": true, "result": new.collect::<Vec<_>>()}));
    }

    let content_type = request.headers()[CONTENT_TYPE].to_str().unwrap().to_owned();
    let said = if content_type.starts_with("multipart/") {
        let mut form = Multipart::from_request(request, &()).await.unwrap();
        let mut heading = String::new();
        let mut size = 0;
        while let Some(field) = form.next_field().await.unwrap() {
            let name = field.name().unwrap().to_owned();
            let bytes = field.bytes().await.unwrap();
            match name.as_str() {
                "rich_message" => {
                    let message = serde_json::from_slice::<Value>(&bytes).unwrap();
                    heading = message["blocks"][1]["text"].as_str().unwrap().to_owned();
                }
                "photo-1" => size = bytes.len(),
                _ => {}
            }
        }
        format!("{heading} + {size} bytes")
    } else {
        let Json(sent) = Json::<Value>::from_request(request, &()).await.unwrap();
        sent["text"].as_str().unwrap().to_owned()
    };

    let mut chat = chat.lock().await;
    chat.said.push(said);
    let number = 500 + chat.said.len();
    Json(json!({"ok": true, "result": {"message_id": number, "chat": {"id": 100}}}))
}
