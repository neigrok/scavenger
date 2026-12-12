use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use broker_actions::schedules::put_schedule::{PutSchedule, PutScheduleError};
use broker_domain::schedule::Saved;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::inputs::JsonBody;
use crate::router::ApiState;
use crate::schedules::schemas::{ScheduleAsOfOut, ScheduleIn, parsed_schedule_id};

pub async fn put_schedule(
    State(state): State<ApiState>,
    seeker: SeekerCaller,
    Path(id): Path<String>,
    body: JsonBody,
) -> Result<(StatusCode, Json<ScheduleAsOfOut>), ApiError> {
    let sent: ScheduleIn = body.read()?;
    let terms = sent.terms()?;
    let Some(schedule_id) = parsed_schedule_id(&id) else {
        return Err(ApiError::new(
            ErrorCode::Invalid,
            format!("a schedule id must be a UUID, not {id:?}"),
        ));
    };

    let saved =
        PutSchedule::new(state.store()).run(seeker.client().id(), schedule_id, terms).await?;

    let events_seq = saved.events_seq();
    match saved.into_value() {
        Saved::Created(schedule) => Ok((
            StatusCode::CREATED,
            Json(ScheduleAsOfOut::new(&schedule, events_seq)),
        )),
        Saved::Changed(schedule) | Saved::Unchanged(schedule) => Ok((
            StatusCode::OK,
            Json(ScheduleAsOfOut::new(&schedule, events_seq)),
        )),
    }
}

impl From<PutScheduleError> for ApiError {
    fn from(error: PutScheduleError) -> Self {
        match error {
            PutScheduleError::Refused(refused) => ApiError::from(refused),
            PutScheduleError::Store(error) => ApiError::from(error),
        }
    }
}
