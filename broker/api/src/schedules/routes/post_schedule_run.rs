use axum::Json;
use axum::extract::{Path, State};
use broker_actions::schedules::run_schedule::{RunSchedule, RunScheduleError};
use broker_domain::schedule::RunError;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::inputs::JsonBody;
use crate::router::ApiState;
use crate::schedules::schemas::{RunIn, ScheduleAsOfOut, parsed_schedule_id};

pub async fn post_schedule_run(
    State(state): State<ApiState>,
    seeker: SeekerCaller,
    Path(id): Path<String>,
    body: JsonBody,
) -> Result<Json<ScheduleAsOfOut>, ApiError> {
    let sent: RunIn = body.read()?;
    let order_id = sent.order()?;
    let Some(schedule_id) = parsed_schedule_id(&id) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no schedule {id}"),
        ));
    };

    let schedule =
        RunSchedule::new(state.store()).run(seeker.client().id(), schedule_id, order_id).await?;

    Ok(Json(ScheduleAsOfOut::from(schedule)))
}

impl From<RunScheduleError> for ApiError {
    fn from(error: RunScheduleError) -> Self {
        let message = error.to_string();

        match error {
            RunScheduleError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            RunScheduleError::Refused(refused) => match refused {
                RunError::NotOwner { .. } => ApiError::new(ErrorCode::NotOwner, message),
                RunError::Paused(_) => ApiError::new(ErrorCode::SchedulePaused, message),
                RunError::Ended(_) => ApiError::new(ErrorCode::ScheduleEnded, message),
                RunError::OrderOfAnother { .. }
                | RunError::OrderOutsideSeries { .. }
                | RunError::OrderAskedEarlier { .. } => {
                    ApiError::new(ErrorCode::IdConflict, message)
                }
                RunError::ActiveUntilTooLate => ApiError::new(ErrorCode::Invalid, message),
            },
            RunScheduleError::Store(error) => ApiError::from(error),
        }
    }
}
