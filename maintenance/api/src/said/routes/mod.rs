pub mod delete_said;
pub mod get_said;

use axum::Router;
use axum::routing::{delete, get};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route("/said", get(get_said::get_said))
        .route("/said/{id}", delete(delete_said::delete_said))
}
