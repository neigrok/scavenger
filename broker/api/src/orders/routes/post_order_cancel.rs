use axum::Json;
use axum::extract::{Path, State};
use broker_actions::orders::cancel_order::{CancelOrder, CancelOrderError};
use broker_domain::order::CancelError;
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::orders::schemas::{OrderAsOfOut, parsed_order_id};
use crate::router::ApiState;

pub async fn post_order_cancel(
    State(state): State<ApiState>,
    seeker: SeekerCaller,
    Path(id): Path<String>,
) -> Result<Json<OrderAsOfOut>, ApiError> {
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let cancelled = CancelOrder::new(state.store()).run(seeker.client().id(), order_id).await?;

    Ok(Json(OrderAsOfOut::from(cancelled)))
}

impl From<CancelOrderError> for ApiError {
    fn from(error: CancelOrderError) -> Self {
        let message = error.to_string();

        match error {
            CancelOrderError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            CancelOrderError::Cancel(CancelError::NotOwner { .. }) => {
                ApiError::new(ErrorCode::NotOwner, message)
            }
            CancelOrderError::Cancel(CancelError::OrderNotActive { state, .. }) => {
                ApiError::new(ErrorCode::OrderNotActive, message)
                    .with_detail("state", json!(state.name()))
            }
            CancelOrderError::Store(error) => ApiError::from(error),
        }
    }
}
