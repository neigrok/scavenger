use axum::Json;
use axum::extract::State;
use serde::Serialize;

use crate::router::ApiState;

#[derive(Serialize)]
pub struct HealthOut {
    version: &'static str,
}

pub async fn get_health(State(state): State<ApiState>) -> Json<HealthOut> {
    Json(HealthOut {
        version: state.version(),
    })
}
