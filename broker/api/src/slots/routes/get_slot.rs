use axum::Json;
use axum::extract::{Path, State};
use broker_actions::slots::get_slot::GetSlot;

use crate::api_error::{ApiError, ErrorCode};
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::{SlotAsOfOut, parsed_slot_number};

pub async fn get_slot(
    State(state): State<ApiState>,
    Path((id, n)): Path<(String, String)>,
) -> Result<Json<SlotAsOfOut>, ApiError> {
    let (Some(order_id), Some(n)) = (parsed_order_id(&id), parsed_slot_number(&n)) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {id} has no slot {n}"),
        ));
    };

    let Some(slot) = GetSlot::new(state.store()).run(order_id, n).await? else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {} has no slot {}", order_id.value(), n.value()),
        ));
    };

    Ok(Json(SlotAsOfOut::from(slot)))
}
