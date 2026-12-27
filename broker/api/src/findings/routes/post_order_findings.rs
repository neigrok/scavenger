use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use broker_actions::slots::repeat_finding::{RepeatFinding, RepeatFindingError};
use broker_actions::slots::reserve_slots::ReserveSlotsError;

use crate::api_error::{ApiError, ErrorCode};
use crate::findings::schemas::RepeatIn;
use crate::identity::Caller;
use crate::inputs::JsonBody;
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::SlotAsOfOut;

pub async fn post_order_findings(
    State(state): State<ApiState>,
    caller: Caller,
    Path(id): Path<String>,
    body: JsonBody,
) -> Result<(StatusCode, Json<SlotAsOfOut>), ApiError> {
    let sent: RepeatIn = body.read()?;
    let reservation_id = sent.id()?;
    let fingerprint = sent.fingerprint()?;
    let observed_at = sent.observed_at()?;
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let repeated = RepeatFinding::new(state.store())
        .run(
            caller.id(),
            order_id,
            reservation_id,
            fingerprint,
            observed_at,
        )
        .await?;

    Ok((StatusCode::CREATED, Json(SlotAsOfOut::from(repeated))))
}

impl From<RepeatFindingError> for ApiError {
    fn from(error: RepeatFindingError) -> Self {
        let message = error.to_string();

        match error {
            RepeatFindingError::UnknownOrder(_) => ApiError::new(ErrorCode::NotFound, message),
            RepeatFindingError::UnknownFingerprint { .. } => {
                ApiError::new(ErrorCode::FingerprintUnknown, message)
            }
            RepeatFindingError::Reserve(refused) => {
                ApiError::from(ReserveSlotsError::Reserve(refused))
            }
            RepeatFindingError::Refused(refused) => ApiError::from(refused),
            RepeatFindingError::Store(error) => ApiError::from(error),
        }
    }
}
