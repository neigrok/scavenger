mod delete_counterparty_me;
mod get_counterparties;
mod get_counterparty;
mod put_counterparty_me;

use axum::Router;
use axum::routing::{get, put};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route(
            "/counterparties",
            get(get_counterparties::get_counterparties),
        )
        .route(
            "/counterparties/me",
            put(put_counterparty_me::put_counterparty_me)
                .delete(delete_counterparty_me::delete_counterparty_me),
        )
        .route(
            "/counterparties/{id}",
            get(get_counterparty::get_counterparty),
        )
}
