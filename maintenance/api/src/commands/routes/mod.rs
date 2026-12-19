pub mod put_commands;

use axum::Router;
use axum::routing::put;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route("/commands", put(put_commands::put_commands))
}
