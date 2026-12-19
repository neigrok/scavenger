pub mod get_health;

use axum::Router;
use axum::routing::get;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route("/health", get(get_health::get_health))
}
