mod get_findings;
mod post_order_findings;

use axum::Router;
use axum::routing::{get, post};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route("/findings", get(get_findings::get_findings)).route(
        "/orders/{id}/findings",
        post(post_order_findings::post_order_findings),
    )
}
