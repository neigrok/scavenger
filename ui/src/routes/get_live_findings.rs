use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;

use crate::broker::ids::{LogId, Seq};
use crate::live::live_stream::LiveStream;
use crate::routes::inputs::{FindingsQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::FindingCards;
use crate::views::trouble::trouble;

pub async fn get_live_findings(
    State(state): State<UiState>,
    headers: HeaderMap,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Response {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            return trouble(
                StatusCode::BAD_REQUEST,
                "This address can't be read",
                &error.to_string(),
            );
        }
    };
    let last_event_id = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let Some(since) = last_event_id.or(query.since) else {
        let detail = "a live page names the seq it was drawn at, as since";
        return trouble(
            StatusCode::BAD_REQUEST,
            "This address can't be read",
            detail,
        );
    };
    let log_id = query.log.map(LogId::new);

    let view = Box::new(FindingCards::new(filter));
    LiveStream::new(
        state.log().clone(),
        state.stopping().clone(),
        view,
        log_id,
        Seq::new(since),
    )
    .into_response()
}
