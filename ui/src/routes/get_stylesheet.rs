use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};

pub async fn get_stylesheet() -> ([(&'static str, &'static str); 2], &'static str) {
    let headers = [
        (CONTENT_TYPE.as_str(), "text/css; charset=utf-8"),
        (CACHE_CONTROL.as_str(), "no-cache"),
    ];

    (headers, include_str!("../../assets/ui.css"))
}
