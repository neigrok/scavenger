use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};

use crate::routes::inputs::PathIn;
use crate::views::trouble::trouble;

pub async fn get_asset(PathIn(name): PathIn<String>) -> Response {
    let (media_type, body) = match name.as_str() {
        "ui.css" => (
            "text/css; charset=utf-8",
            include_str!("../../assets/ui.css"),
        ),
        "live.js" => (
            "text/javascript; charset=utf-8",
            include_str!("../../assets/live.js"),
        ),
        _ => {
            let detail = format!("the UI has no asset {name:?}");
            return trouble(StatusCode::NOT_FOUND, "No such asset", &detail);
        }
    };

    (
        [(CONTENT_TYPE, media_type), (CACHE_CONTROL, "no-cache")],
        body,
    )
        .into_response()
}
