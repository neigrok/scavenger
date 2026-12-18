use axum::extract::State;
use axum::response::{IntoResponse, Redirect, Response};
use counterparty::placing::port::BrokerError;

use crate::routes::inputs::{SameOrigin, SchedulePath};
use crate::ui::UiState;
use crate::views::links::schedule_link;
use crate::views::trouble::{BrokerTrouble, failure_status, trouble};

pub async fn post_schedule_resume(
    State(state): State<UiState>,
    _: SameOrigin,
    SchedulePath(id): SchedulePath,
) -> Response {
    match state.broker().resume_schedule(id).await {
        Ok(resumed) => Redirect::to(&schedule_link(resumed.value().id())).into_response(),
        Err(error @ BrokerError::Refused { .. }) => trouble(
            failure_status(&error),
            "The broker refused to resume this schedule",
            &error.to_string(),
        ),
        Err(error) => BrokerTrouble::from(error).into_response(),
    }
}
