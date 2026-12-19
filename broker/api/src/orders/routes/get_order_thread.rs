use axum::Json;
use axum::extract::{Path, State};
use broker_actions::orders::get_thread::GetThread;

use crate::api_error::{ApiError, ErrorCode};
use crate::orders::schemas::{ThreadAsOfOut, parsed_order_id};
use crate::router::ApiState;

pub async fn get_order_thread(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<ThreadAsOfOut>, ApiError> {
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let Some(thread) = GetThread::new(state.store()).run(order_id).await? else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no order {}", order_id.value()),
        ));
    };

    Ok(Json(ThreadAsOfOut::from(thread)))
}
