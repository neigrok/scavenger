use axum::Json;
use axum::extract::{Path, State};
use broker_actions::slots::mark_ready::{MarkReady, MarkReadyError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::Caller;
use crate::inputs::JsonBody;
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::{EnvelopeIn, SlotAsOfOut, parsed_slot_number};

pub async fn post_slot_ready(
    State(state): State<ApiState>,
    caller: Caller,
    Path((id, n)): Path<(String, String)>,
    body: JsonBody,
) -> Result<Json<SlotAsOfOut>, ApiError> {
    let sent: EnvelopeIn = body.read()?;
    let envelope = sent.envelope()?;
    let contents = sent.contents()?;
    let (Some(order_id), Some(n)) = (parsed_order_id(&id), parsed_slot_number(&n)) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {id} has no slot {n}"),
        ));
    };

    let ready =
        MarkReady::new(state.store()).run(caller.id(), order_id, n, envelope, &contents).await?;

    Ok(Json(SlotAsOfOut::from(ready)))
}

impl From<MarkReadyError> for ApiError {
    fn from(error: MarkReadyError) -> Self {
        let message = error.to_string();

        match error {
            MarkReadyError::UnknownSlot { .. } => ApiError::new(ErrorCode::NotFound, message),
            MarkReadyError::Refused(refused) => ApiError::from(refused),
            MarkReadyError::Store(error) => ApiError::from(error),
        }
    }
}
