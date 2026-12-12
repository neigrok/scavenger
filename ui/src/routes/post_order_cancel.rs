use axum::extract::State;
use axum::response::{IntoResponse, Redirect, Response};

use crate::broker::port::BrokerError;
use crate::routes::inputs::{OrderPath, SameOrigin};
use crate::ui::UiState;
use crate::views::links::order_link;
use crate::views::trouble::{failure_status, trouble};

pub async fn post_order_cancel(
    State(state): State<UiState>,
    _: SameOrigin,
    OrderPath(order): OrderPath,
) -> Response {
    match state.broker().cancel(order).await {
        Ok(cancelled) => Redirect::to(&order_link(cancelled.order().id())).into_response(),
        Err(error @ BrokerError::Refused { .. }) => trouble(
            failure_status(&error),
            "The broker refused to cancel this order",
            &error.to_string(),
        ),
        Err(error) => error.into_response(),
    }
}
