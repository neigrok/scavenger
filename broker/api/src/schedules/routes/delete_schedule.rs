use axum::extract::{Path, State};
use axum::http::StatusCode;
use broker_actions::schedules::end_schedule::{EndSchedule, EndScheduleError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::router::ApiState;
use crate::schedules::schemas::parsed_schedule_id;

pub async fn delete_schedule(
    State(state): State<ApiState>,
    seeker: SeekerCaller,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let Some(schedule_id) = parsed_schedule_id(&id) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no schedule {id}"),
        ));
    };

    EndSchedule::new(state.store()).run(seeker.client().id(), schedule_id).await?;

    Ok(StatusCode::NO_CONTENT)
}

impl From<EndScheduleError> for ApiError {
    fn from(error: EndScheduleError) -> Self {
        let message = error.to_string();

        match error {
            EndScheduleError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            EndScheduleError::Refused(refused) => ApiError::from(refused),
            EndScheduleError::Store(error) => ApiError::from(error),
        }
    }
}
