use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use uuid::Uuid;

use crate::broker::ids::OrderId;
use crate::broker::port::BrokerError;
use crate::routes::inputs::{PathIn, SameOrigin};
use crate::ui::UiState;
use crate::views::links::order_link;
use crate::views::trouble::trouble;

pub async fn post_order_cancel(
    State(state): State<UiState>,
    _: SameOrigin,
    PathIn(id): PathIn<String>,
) -> Response {
    let Ok(id) = Uuid::parse_str(&id) else {
        let detail = format!("{id:?} isn't an order id");
        return trouble(StatusCode::NOT_FOUND, "No such order", &detail);
    };
    let order = OrderId::new(id);

    match state.broker().cancel(order).await {
        Ok(cancelled) => Redirect::to(&order_link(cancelled.order().id())).into_response(),
        Err(BrokerError::Refused {
            status,
            code,
            message,
        }) => {
            let detail = format!("{code} {message}");
            trouble(status, "The broker refused to cancel this order", &detail)
        }
        Err(error) => error.into_response(),
    }
}
