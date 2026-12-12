mod get_events;

use axum::Router;
use axum::routing::get;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route("/events", get(get_events::get_events))
}
