use axum::Json;
use axum::extract::{Path, State};
use broker_actions::orders::get_order::GetOrder;

use crate::api_error::{ApiError, ErrorCode};
use crate::orders::schemas::{OrderAsOfOut, parsed_order_id};
use crate::router::ApiState;

pub async fn get_order(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<OrderAsOfOut>, ApiError> {
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let Some(order) = GetOrder::new(state.store()).run(order_id).await? else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no order {}", order_id.value()),
        ));
    };

    Ok(Json(OrderAsOfOut::from(order)))
}
