use axum::Json;
use axum::extract::{Path, State};
use broker_actions::slots::release_slot::{ReleaseSlot, ReleaseSlotError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::FinderCaller;
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::{SlotAsOfOut, parsed_slot_number};

pub async fn post_slot_release(
    State(state): State<ApiState>,
    finder: FinderCaller,
    Path((id, n)): Path<(String, String)>,
) -> Result<Json<SlotAsOfOut>, ApiError> {
    let (Some(order_id), Some(n)) = (parsed_order_id(&id), parsed_slot_number(&n)) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {id} has no slot {n}"),
        ));
    };

    let released = ReleaseSlot::new(state.store()).run(finder.client().id(), order_id, n).await?;

    Ok(Json(SlotAsOfOut::from(released)))
}

impl From<ReleaseSlotError> for ApiError {
    fn from(error: ReleaseSlotError) -> Self {
        let message = error.to_string();

        match error {
            ReleaseSlotError::UnknownSlot { .. } => ApiError::new(ErrorCode::NotFound, message),
            ReleaseSlotError::Refused(refused) => ApiError::from(refused),
            ReleaseSlotError::Store(error) => ApiError::from(error),
        }
    }
}
