use axum::http::{StatusCode, Uri};
use axum::response::Response;

use crate::views::trouble::trouble;

pub async fn not_found(uri: Uri) -> Response {
    let detail = format!("the UI has no page at {}", uri.path());

    trouble(StatusCode::NOT_FOUND, "No page here", &detail)
}
