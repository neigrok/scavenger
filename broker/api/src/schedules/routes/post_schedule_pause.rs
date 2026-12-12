use axum::Json;
use axum::extract::{Path, State};
use broker_actions::schedules::pause_schedule::{PauseSchedule, PauseScheduleError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::router::ApiState;
use crate::schedules::schemas::{ScheduleAsOfOut, parsed_schedule_id};

pub async fn post_schedule_pause(
    State(state): State<ApiState>,
    seeker: SeekerCaller,
    Path(id): Path<String>,
) -> Result<Json<ScheduleAsOfOut>, ApiError> {
    let Some(schedule_id) = parsed_schedule_id(&id) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no schedule {id}"),
        ));
    };

    let schedule = PauseSchedule::new(state.store()).run(seeker.client().id(), schedule_id).await?;

    Ok(Json(ScheduleAsOfOut::from(schedule)))
}

impl From<PauseScheduleError> for ApiError {
    fn from(error: PauseScheduleError) -> Self {
        let message = error.to_string();

        match error {
            PauseScheduleError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            PauseScheduleError::Refused(refused) => ApiError::from(refused),
            PauseScheduleError::Store(error) => ApiError::from(error),
        }
    }
}
