use axum::Json;
use serde::Serialize;

#[derive(Serialize)]
pub struct HealthOut {
    status: &'static str,
}

pub async fn get_health() -> Json<HealthOut> {
    Json(HealthOut { status: "ok" })
}
