use axum::extract::{Path, State};
use axum::http::StatusCode;
use maintenance_actions::said::forget_said::ForgetSaid;
use maintenance_domain::ids::SaidId;
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::Caller;
use crate::router::ApiState;

// what the caller has read is forgotten; forgotten already, it is as good as forgotten
pub async fn delete_said(
    State(state): State<ApiState>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = Uuid::parse_str(&id).map_err(|error| {
        ApiError::new(
            ErrorCode::BadRequest,
            format!("{id:?} is no id of what was said: {error}"),
        )
    })?;

    ForgetSaid::new(state.said()).run(caller.client(), SaidId::from_uuid(id)).await?;

    Ok(StatusCode::NO_CONTENT)
}
