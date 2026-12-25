use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Request, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Map, Value, json};
use tracing::{error, warn};

use crate::bot_call::{BotCall, Upload};
use crate::shoppers::{Shopper, Shoppers};
use crate::store::Store;
use crate::telegram::Telegram;
use crate::update::MessageKey;

const LARGEST_CALL: usize = 64 * 1024 * 1024;
const LONGEST_WAIT: u64 = 50;

pub struct Coordinator {
    pub shoppers: Shoppers,
    pub store: Store,
    pub telegram: Telegram,
}

// Telegram's Bot API as a shopper calls it, so that each talks as if the bot were its own
pub fn router(coordinator: Arc<Coordinator>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/{bot}/{method}", post(take_call))
        .layer(DefaultBodyLimit::max(LARGEST_CALL))
        .with_state(coordinator)
}

// a refusal in Telegram's own shape, which is how a shopper reads it
struct Refusal {
    status: StatusCode,
    description: String,
}

impl Refusal {
    fn new(status: StatusCode, description: &str) -> Self {
        Self {
            status,
            description: description.to_owned(),
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let body = json!({
            "ok": false,
            "error_code": self.status.as_u16(),
            "description": self.description,
        });

        (self.status, Json(body)).into_response()
    }
}

async fn take_call(
    State(coordinator): State<Arc<Coordinator>>,
    Path((bot, method)): Path<(String, String)>,
    request: Request,
) -> Result<Response, Refusal> {
    let token = bot.strip_prefix("bot").unwrap_or_default();
    let Some(shopper) = coordinator.shoppers.by_token(token) else {
        return Err(Refusal::new(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };

    let call = read_call(&method, request).await?;
    match method.as_str() {
        "getUpdates" => updates(&coordinator, shopper, call.parameters()).await,
        _ => pass_on(&coordinator, shopper, call).await,
    }
}

async fn updates(
    coordinator: &Coordinator,
    shopper: &Shopper,
    asked: &Map<String, Value>,
) -> Result<Response, Refusal> {
    let offset = asked.get("offset").and_then(Value::as_i64).unwrap_or(0);
    let wait = asked.get("timeout").and_then(Value::as_u64).unwrap_or(0).min(LONGEST_WAIT);
    if offset < 0 {
        return Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "the coordinator gives updates in order only",
        ));
    }

    let updates = coordinator.store.updates_from(shopper, offset, Duration::from_secs(wait));
    match updates.await {
        Ok(updates) => Ok(Json(json!({ "ok": true, "result": updates })).into_response()),
        Err(error) => {
            error!(%error, shopper = shopper.name(), "a shopper can't be given its updates");
            Err(Refusal::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the coordinator can't read its updates",
            ))
        }
    }
}

async fn pass_on(
    coordinator: &Coordinator,
    shopper: &Shopper,
    call: BotCall,
) -> Result<Response, Refusal> {
    let call = if coordinator.shoppers.are_several() {
        call.marked(shopper)
            .map_err(|error| Refusal::new(StatusCode::BAD_REQUEST, &error.to_string()))?
    } else {
        call
    };

    let answer = coordinator.telegram.send(&call).await.map_err(|error| {
        warn!(%error, shopper = shopper.name(), method = call.method(), "a call didn't reach Telegram");
        Refusal::new(StatusCode::BAD_GATEWAY, &error.to_string())
    })?;

    // the message is out: were it told as failed, the shopper would send it twice
    let result = &answer.body()["result"];
    let sent = result.as_array().map_or(std::slice::from_ref(result), Vec::as_slice);
    for message in sent.iter().filter_map(MessageKey::read) {
        if let Err(error) = coordinator.store.keep_sent(message, shopper).await {
            error!(%error, shopper = shopper.name(), "a reply to a message sent will go to all shoppers");
        }
    }

    Ok((answer.status(), Json(answer.body())).into_response())
}

// a call comes as JSON, or as a form when it carries files, whose fields are JSON written as text
async fn read_call(method: &str, request: Request) -> Result<BotCall, Refusal> {
    let unreadable = |reason: String| Refusal::new(StatusCode::BAD_REQUEST, &reason);
    let content_type = request.headers().get(CONTENT_TYPE).and_then(|kind| kind.to_str().ok());
    if !content_type.is_some_and(|kind| kind.starts_with("multipart/form-data")) {
        let Json(parameters) = Json::<Map<String, Value>>::from_request(request, &())
            .await
            .map_err(|error| unreadable(error.to_string()))?;

        return Ok(BotCall::new(method, parameters, Vec::new()));
    }

    let mut form = Multipart::from_request(request, &())
        .await
        .map_err(|error| unreadable(error.to_string()))?;
    let mut parameters = Map::new();
    let mut uploads = Vec::new();
    while let Some(field) =
        form.next_field().await.map_err(|error| unreadable(error.to_string()))?
    {
        let name = field.name().unwrap_or_default().to_owned();
        let file_name = field.file_name().map(str::to_owned);
        let media_type = field.content_type().unwrap_or("application/octet-stream").to_owned();
        let bytes = field.bytes().await.map_err(|error| unreadable(error.to_string()))?;

        if let Some(file_name) = file_name {
            uploads.push(Upload {
                field: name,
                file_name,
                media_type,
                bytes,
            });
            continue;
        }

        let text = String::from_utf8_lossy(&bytes).into_owned();
        let value = match name.as_str() {
            "rich_message" | "media" => serde_json::from_str(&text)
                .map_err(|error| unreadable(format!("{name} isn't JSON: {error}")))?,
            _ => Value::String(text),
        };
        parameters.insert(name, value);
    }

    Ok(BotCall::new(method, parameters, uploads))
}
