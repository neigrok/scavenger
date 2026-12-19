pub mod post_code;
pub mod post_note;

use axum::Router;
use axum::routing::post;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route("/notes", post(post_note::post_note))
        .route("/codes", post(post_code::post_code))
}
