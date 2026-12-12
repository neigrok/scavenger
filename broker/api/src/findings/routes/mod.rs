mod get_findings;

use axum::Router;
use axum::routing::get;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route("/findings", get(get_findings::get_findings))
}
