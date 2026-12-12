use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use broker_actions::slots::reserve_slots::{ReserveSlots, ReserveSlotsError};
use broker_domain::order::{Answer, ReserveError, Reserved};
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::FinderCaller;
use crate::inputs::JsonBody;
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::{NumbersAsOfOut, ReservationIn};

pub async fn post_order_slots(
    State(state): State<ApiState>,
    finder: FinderCaller,
    Path(id): Path<String>,
    body: JsonBody,
) -> Result<(StatusCode, Json<NumbersAsOfOut>), ApiError> {
    let sent: ReservationIn = body.read()?;
    let reservation_id = sent.id()?;
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let reserved = ReserveSlots::new(state.store())
        .run(finder.client().id(), order_id, reservation_id, sent.count())
        .await?;

    let events_seq = reserved.events_seq();
    match reserved.into_value() {
        Reserved::New(reservation) => Ok((
            StatusCode::CREATED,
            Json(NumbersAsOfOut::new(&reservation, events_seq)),
        )),
        Reserved::Repeat(reservation) => Ok((
            StatusCode::OK,
            Json(NumbersAsOfOut::new(&reservation, events_seq)),
        )),
    }
}

impl From<ReserveSlotsError> for ApiError {
    fn from(error: ReserveSlotsError) -> Self {
        let message = error.to_string();

        match error {
            ReserveSlotsError::Reserve(
                ReserveError::OnAnotherOrder { .. }
                | ReserveError::ByAnother { .. }
                | ReserveError::AnotherCount { .. },
            ) => ApiError::new(ErrorCode::IdConflict, message),
            ReserveSlotsError::Reserve(ReserveError::UnknownOrder(_)) => {
                ApiError::new(ErrorCode::NotFound, message)
            }
            ReserveSlotsError::Reserve(ReserveError::NotInAudience { .. }) => {
                ApiError::new(ErrorCode::NotInAudience, message)
            }
            ReserveSlotsError::Reserve(ReserveError::OrderNotActive { state, .. }) => {
                ApiError::new(ErrorCode::OrderNotActive, message)
                    .with_detail("state", json!(state.name()))
            }
            ReserveSlotsError::Reserve(ReserveError::NeedsYes { answer, .. }) => {
                ApiError::new(ErrorCode::NeedsYes, message)
                    .with_detail("answer", json!(answer.map_or("none", Answer::name)))
            }
            ReserveSlotsError::Reserve(ReserveError::Count(_)) => {
                ApiError::new(ErrorCode::Invalid, message)
            }
            ReserveSlotsError::Store(error) => ApiError::from(error),
        }
    }
}
