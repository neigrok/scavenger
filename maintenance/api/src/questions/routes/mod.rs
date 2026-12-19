pub mod put_question;

use axum::Router;
use axum::routing::put;

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new().route("/questions/{key}", put(put_question::put_question))
}
