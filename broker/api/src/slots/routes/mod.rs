mod delete_slot_file;
mod get_order_slots;
mod get_slot;
mod get_slot_file;
mod post_known_files;
mod post_order_slots;
mod post_slot_ready;
mod post_slot_release;
mod put_slot_file;

use axum::Router;
use axum::routing::{get, post};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route(
            "/orders/{id}/slots",
            get(get_order_slots::get_order_slots).post(post_order_slots::post_order_slots),
        )
        .route("/orders/{id}/slots/{n}", get(get_slot::get_slot))
        .route(
            "/orders/{id}/slots/{n}/ready",
            post(post_slot_ready::post_slot_ready),
        )
        .route(
            "/orders/{id}/slots/{n}/release",
            post(post_slot_release::post_slot_release),
        )
        .route(
            "/orders/{id}/slots/{n}/files/{*name}",
            get(get_slot_file::get_slot_file)
                .put(put_slot_file::put_slot_file)
                .delete(delete_slot_file::delete_slot_file),
        )
        .route("/files/known", post(post_known_files::post_known_files))
}
