use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use broker_actions::orders::publish_order::{PublishOrder, PublishOrderError};
use broker_domain::order::{Publication, PublishError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::SeekerCaller;
use crate::inputs::JsonBody;
use crate::orders::schemas::{OrderAsOfOut, OrderIn};
use crate::router::ApiState;
use crate::wire::wire_time;

pub async fn post_orders(
    State(state): State<ApiState>,
    seeker: SeekerCaller,
    body: JsonBody,
) -> Result<(StatusCode, Json<OrderAsOfOut>), ApiError> {
    let sent: OrderIn = body.read()?;
    let id = sent.id()?;
    let terms = sent.terms()?;

    let published = PublishOrder::new(state.store()).run(seeker.client().id(), id, terms).await?;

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
