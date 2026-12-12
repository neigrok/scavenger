use axum::http::{Method, Uri};
use axum::{Router, middleware};
use tower_http::trace::TraceLayer;

use crate::api_error::{ApiError, ErrorCode};
use crate::health;
use crate::identity::{Clients, authenticate};
use crate::request_log::{RequestFinished, RequestSpan};

#[derive(Clone)]
pub struct ApiState {
    version: &'static str,
    clients: Clients,
}

impl ApiState {
    pub fn new(version: &'static str, clients: Clients) -> Self {
        Self { version, clients }
    }

    pub fn version(&self) -> &'static str {
        self.version
    }

    pub fn clients(&self) -> &Clients {
        &self.clients
    }
}

pub fn router(state: ApiState) -> Router {
    let authenticated = Router::new();
    let open = health::routes::routes();

    layered(authenticated, open, state)
}

pub(crate) fn layered(
    authenticated: Router<ApiState>,
    open: Router<ApiState>,
    state: ApiState,
) -> Router {
    let authentication = middleware::from_fn_with_state(state.clone(), authenticate);
    let request_log =
        TraceLayer::new_for_http().make_span_with(RequestSpan).on_response(RequestFinished);

    authenticated
        .fallback(|method: Method, uri: Uri| async move {
            ApiError::new(
                ErrorCode::NotFound,
                format!("no route for {method} {}", uri.path()),
            )
        })
        .layer(authentication)
        .merge(open)
        .layer(request_log)
        .with_state(state)
}
