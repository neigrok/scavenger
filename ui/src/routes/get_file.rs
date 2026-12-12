use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};

use crate::broker::{BrokerError, FileName, OrderId};
use crate::ui::UiState;

pub async fn get_file(
    State(state): State<UiState>,
    Path((order, n, name)): Path<(String, u64, String)>,
) -> Result<Response, BrokerError> {
    let order = OrderId::new(order);
    let name = FileName::new(name);
    let download = state.broker().file(&order, n, &name).await?;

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

    Ok((headers, Body::from_stream(download.into_bytes())).into_response())
}
