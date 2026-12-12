use axum::Router;
use tower_http::trace::TraceLayer;

use crate::health;
use crate::request_log::{RequestFinished, RequestSpan};

#[derive(Clone)]
pub struct ApiState {
    version: &'static str,
}

impl ApiState {
    pub fn new(version: &'static str) -> Self {
        Self { version }
    }

    pub fn version(&self) -> &'static str {
        self.version
    }
}

pub fn router(state: ApiState) -> Router {
    let request_log =
        TraceLayer::new_for_http().make_span_with(RequestSpan).on_response(RequestFinished);

    Router::new().merge(health::routes::routes()).layer(request_log).with_state(state)
}
