use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::http::{Method, Uri};
use axum::{Router, middleware};
use broker_actions::files::FileStore;
use broker_actions::store::Store;
use tokio_util::sync::CancellationToken;
use tower_http::trace::TraceLayer;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::{Clients, authenticate};
use crate::inputs::MAX_JSON_BODY;
use crate::request_log::{RequestFinished, RequestSpan};
use crate::{counterparties, events, findings, health, orders, schedules, slots};

#[derive(Clone)]
pub struct ApiState {
    version: &'static str,
    clients: Clients,
    store: Arc<dyn Store>,
    files: Arc<dyn FileStore>,
    shutdown: CancellationToken,
}

impl ApiState {
    pub fn new(
        version: &'static str,
        clients: Clients,
        store: Arc<dyn Store>,
        files: Arc<dyn FileStore>,
        shutdown: CancellationToken,
    ) -> Self {
        Self {
            version,
            clients,
            store,
            files,
            shutdown,
        }
    }

    pub fn version(&self) -> &'static str {
        self.version
    }

    pub fn clients(&self) -> &Clients {
        &self.clients
    }

    pub fn store(&self) -> &dyn Store {
        &*self.store
    }

    pub fn files(&self) -> &dyn FileStore {
        &*self.files
    }

    pub fn shutdown(&self) -> &CancellationToken {
        &self.shutdown
    }
}

pub fn router(state: ApiState) -> Router {
    let authenticated = Router::new()
        .merge(counterparties::routes::routes())
        .merge(findings::routes::routes())
        .merge(orders::routes::routes())
        .merge(schedules::routes::routes())
        .merge(slots::routes::routes())
        .merge(events::routes::routes());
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
        .fallback(no_route)
        .method_not_allowed_fallback(no_route)
        .layer(authentication)
        .merge(open.method_not_allowed_fallback(no_route))
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY))
        .layer(request_log)
        .with_state(state)
}

pub async fn no_route(method: Method, uri: Uri) -> ApiError {
    ApiError::new(
        ErrorCode::NotFound,
        format!("no route for {method} {}", uri.path()),
    )
}
