use axum::Json;
use axum::extract::{Path, State};
use broker_actions::orders::mark_looked::{MarkLooked, MarkLookedError};
use broker_domain::order::{Answer, LookedError};
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::FinderCaller;
use crate::orders::schemas::{OfferAsOfOut, parsed_order_id};
use crate::router::ApiState;

pub async fn post_order_looked(
    State(state): State<ApiState>,
    finder: FinderCaller,
    Path(id): Path<String>,
) -> Result<Json<OfferAsOfOut>, ApiError> {
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let looked = MarkLooked::new(state.store()).run(finder.client().id(), order_id).await?;

    Ok(Json(OfferAsOfOut::new(&looked, finder.client().id())))
}

impl From<MarkLookedError> for ApiError {
    fn from(error: MarkLookedError) -> Self {
        let message = error.to_string();

        match error {
            MarkLookedError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            MarkLookedError::Looked(LookedError::NotInAudience { .. }) => {
                ApiError::new(ErrorCode::NotInAudience, message)
            }
            MarkLookedError::Looked(LookedError::OrderNotActive { state, .. }) => {
                ApiError::new(ErrorCode::OrderNotActive, message)
                    .with_detail("state", json!(state.name()))
            }
            MarkLookedError::Looked(LookedError::NeedsYes { answer, .. }) => {
                ApiError::new(ErrorCode::NeedsYes, message)
                    .with_detail("answer", json!(answer.map_or("none", Answer::name)))
            }
            MarkLookedError::Store(error) => ApiError::from(error),
        }
    }
}
