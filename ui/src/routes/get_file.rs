use axum::body::Body;
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use counterparty::placing::ids::{FileName, OrderId};
use uuid::Uuid;

use crate::routes::inputs::PathIn;
use crate::ui::UiState;
use crate::views::trouble::{BrokerTrouble, trouble};

pub async fn get_file(
    State(state): State<UiState>,
    PathIn((order, n, name)): PathIn<(String, String, String)>,
) -> Response {
    let Ok(order) = Uuid::parse_str(&order) else {
        let detail = format!("{order:?} isn't an order id");
        return trouble(StatusCode::NOT_FOUND, "No such file", &detail);
    };
    let Ok(n) = n.parse::<u64>() else {
        let detail = format!("{n:?} isn't a slot number");
        return trouble(StatusCode::NOT_FOUND, "No such file", &detail);
    };
    let name = match FileName::new(name) {
        Ok(name) => name,
        Err(error) => return trouble(StatusCode::NOT_FOUND, "No such file", &error.to_string()),
    };

    let download = match state.broker().file(OrderId::new(order), n, &name).await {
        Ok(download) => download,
        Err(error) => return BrokerTrouble::from(error).into_response(),
    };

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, download.media_type().clone());
    if let Some(size) = download.size() {
        headers.insert(CONTENT_LENGTH, HeaderValue::from(size));
    }
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CONTENT_DISPOSITION, HeaderValue::from_static("attachment"));
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );

    (headers, Body::from_stream(download.into_bytes())).into_response()
}
