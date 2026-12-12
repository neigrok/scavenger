use axum::extract::{Path, State};
use axum::http::StatusCode;
use broker_actions::slots::remove_file::{RemoveFile, RemoveFileError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::FinderCaller;
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::parsed_slot_number;

pub async fn delete_slot_file(
    State(state): State<ApiState>,
    finder: FinderCaller,
    Path((id, n, name)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    let (Some(order_id), Some(n)) = (parsed_order_id(&id), parsed_slot_number(&n)) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {id} has no slot {n}"),
        ));
    };

    RemoveFile::new(state.store()).run(finder.client().id(), order_id, n, &name).await?;

    Ok(StatusCode::NO_CONTENT)
}

impl From<RemoveFileError> for ApiError {
    fn from(error: RemoveFileError) -> Self {
        let message = error.to_string();

        match error {
            RemoveFileError::UnknownSlot { .. } => ApiError::new(ErrorCode::NotFound, message),
            RemoveFileError::Refused(refused) => ApiError::from(refused),
            RemoveFileError::Store(error) => ApiError::from(error),
        }
    }
}
