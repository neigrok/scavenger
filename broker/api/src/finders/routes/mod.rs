mod delete_finder_me;
mod get_finder;
mod get_finders;
mod put_finder_me;

use axum::Router;
use axum::routing::{get, put};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route("/finders", get(get_finders::get_finders))
        .route(
            "/finders/me",
            put(put_finder_me::put_finder_me).delete(delete_finder_me::delete_finder_me),
        )
        .route("/finders/{id}", get(get_finder::get_finder))
}
