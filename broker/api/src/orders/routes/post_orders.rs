use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use broker_actions::orders::publish_order::{PublishOrder, PublishOrderError};
use broker_domain::order::{Answer, Publication, PublishError};
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::Caller;
use crate::inputs::JsonBody;
use crate::orders::schemas::{OrderAsOfOut, OrderIn};
use crate::router::ApiState;
use crate::wire::wire_time;

pub async fn post_orders(
    State(state): State<ApiState>,
    caller: Caller,
    body: JsonBody,
) -> Result<(StatusCode, Json<OrderAsOfOut>), ApiError> {
    let sent: OrderIn = body.read()?;
    let id = sent.id()?;
    let terms = sent.terms()?;
    let serves = sent.serves()?;

    let published = PublishOrder::new(state.store()).run(caller.id(), id, terms, serves).await?;

    let events_seq = published.events_seq();
    let at = published.at();
    match published.into_value() {
        Publication::New(order) => Ok((
            StatusCode::CREATED,
            Json(OrderAsOfOut::new(&order, events_seq, at)),
        )),
        Publication::Repeat(order) => Ok((
            StatusCode::OK,
            Json(OrderAsOfOut::new(&order, events_seq, at)),
        )),
    }
}

impl From<PublishOrderError> for ApiError {
    fn from(error: PublishOrderError) -> Self {
        let message = error.to_string();

        match error {
            PublishOrderError::UnknownServed(_) => ApiError::new(ErrorCode::Invalid, message),
            PublishOrderError::Publish(PublishError::ServedNotActive { state, .. }) => {
                ApiError::new(ErrorCode::OrderNotActive, message)
                    .with_detail("state", json!(state.name()))
            }
            PublishOrderError::Publish(PublishError::ServedWithoutYes { answer, .. }) => {
                ApiError::new(ErrorCode::NeedsYes, message)
                    .with_detail("answer", json!(answer.map_or("none", Answer::name)))
            }
            PublishOrderError::Publish(PublishError::OutlivesServed {
                served,
                active_until,
                served_until,
            }) => ApiError::new(
                ErrorCode::Invalid,
                format!(
                    "active_until {} is after {}, when order {} it serves ends",
                    wire_time(active_until),
                    wire_time(served_until),
                    served.value()
                ),
            ),
            PublishOrderError::Publish(
                PublishError::PublishedByAnother { .. } | PublishError::PublishedWithAnotherBody(_),
            ) => ApiError::new(ErrorCode::IdConflict, message),
            PublishOrderError::Publish(PublishError::ActiveUntilPassed { active_until, now }) => {
                ApiError::new(
                    ErrorCode::Invalid,
                    format!(
                        "active_until {} has passed: it is {} now",
                        wire_time(active_until),
                        wire_time(now)
                    ),
                )
            }
            PublishOrderError::Store(error) => ApiError::from(error),
        }
    }
}
