use axum::Json;
use axum::extract::{Path, State};
use broker_actions::schedules::get_schedule::GetSchedule;

use crate::api_error::{ApiError, ErrorCode};
use crate::router::ApiState;
use crate::schedules::schemas::{ScheduleAsOfOut, parsed_schedule_id};

pub async fn get_schedule(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<ScheduleAsOfOut>, ApiError> {
    let Some(schedule_id) = parsed_schedule_id(&id) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no schedule {id}"),
        ));
    };

    let Some(schedule) = GetSchedule::new(state.store()).run(schedule_id).await? else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no schedule {}", schedule_id.value()),
        ));
    };

    Ok(Json(ScheduleAsOfOut::from(schedule)))
}
