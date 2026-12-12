use axum::Json;
use axum::extract::{Path, State};
use broker_actions::schedules::resume_schedule::{ResumeSchedule, ResumeScheduleError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::router::ApiState;
use crate::schedules::schemas::{ScheduleAsOfOut, parsed_schedule_id};

pub async fn post_schedule_resume(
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

    let schedule =
        ResumeSchedule::new(state.store()).run(seeker.client().id(), schedule_id).await?;

    Ok(Json(ScheduleAsOfOut::from(schedule)))
}

impl From<ResumeScheduleError> for ApiError {
    fn from(error: ResumeScheduleError) -> Self {
        let message = error.to_string();

        match error {
            ResumeScheduleError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            ResumeScheduleError::Refused(refused) => ApiError::from(refused),
            ResumeScheduleError::Store(error) => ApiError::from(error),
        }
    }
}
