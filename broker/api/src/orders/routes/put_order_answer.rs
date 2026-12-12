use axum::Json;
use axum::extract::{Path, State};
use broker_actions::orders::answer_offer::{AnswerOffer, AnswerOfferError};
use broker_domain::order::{AnswerError, Reason};
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::FinderCaller;
use crate::inputs::JsonBody;
use crate::orders::schemas::{AnswerIn, OfferAsOfOut, parsed_order_id};
use crate::router::ApiState;

pub async fn put_order_answer(
    State(state): State<ApiState>,
    finder: FinderCaller,
    Path(id): Path<String>,
    body: JsonBody,
) -> Result<Json<OfferAsOfOut>, ApiError> {
    let sent: AnswerIn = body.read()?;
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };
    let reason = sent.reason();

    let answered = AnswerOffer::new(state.store())
        .run(finder.client().id(), order_id, sent.answer.into(), reason)
        .await?;

    Ok(Json(OfferAsOfOut::new(&answered, finder.client().id())))
}

impl From<AnswerOfferError> for ApiError {
    fn from(error: AnswerOfferError) -> Self {
        let message = error.to_string();

        match error {
            AnswerOfferError::NotFound(_) => ApiError::new(ErrorCode::NotFound, message),
            AnswerOfferError::Answer(AnswerError::NotInAudience { .. }) => {
                ApiError::new(ErrorCode::NotInAudience, message)
            }
            AnswerOfferError::Answer(AnswerError::OrderNotActive { state, .. }) => {
                ApiError::new(ErrorCode::OrderNotActive, message)
                    .with_detail("state", json!(state.name()))
            }
            AnswerOfferError::Answer(AnswerError::AnswerFinal { given, .. }) => {
                ApiError::new(ErrorCode::AnswerFinal, message)
                    .with_detail("answer", json!(given.answer().name()))
                    .with_detail("reason", json!(given.reason().map(Reason::as_str)))
            }
            AnswerOfferError::Answer(
                AnswerError::ReasonRequired | AnswerError::ReasonLength(_),
            ) => ApiError::new(ErrorCode::Invalid, message),
            AnswerOfferError::Store(error) => ApiError::from(error),
        }
    }
}
