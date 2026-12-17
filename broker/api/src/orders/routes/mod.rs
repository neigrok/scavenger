mod get_order;
mod get_orders;
mod post_order_cancel;
mod post_order_looked;
mod post_orders;
mod put_order_answer;

use axum::Router;
use axum::routing::{get, post, put};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route(
            "/orders",
            get(get_orders::get_orders).post(post_orders::post_orders),
        )
        .route("/orders/{id}", get(get_order::get_order))
        .route(
            "/orders/{id}/cancel",
            post(post_order_cancel::post_order_cancel),
        )
        .route(
            "/orders/{id}/answer",
            put(put_order_answer::put_order_answer),
        )
        .route(
            "/orders/{id}/looked",
            post(post_order_looked::post_order_looked),
        )
}
