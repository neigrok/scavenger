mod post_order_slots;

use axum::Router;
use axum::routing::post;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route(
        "/orders/{id}/slots",
        post(post_order_slots::post_order_slots),
    )
}
