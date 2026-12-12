use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use maud::Markup;

use crate::broker::findings::FindingFilter;
use crate::broker::ids::{LogId, Seq};
use crate::broker::log::{EventKind, LoggedEvent};
use crate::live::live_stream::{LiveStream, LiveView};
use crate::routes::inputs::{FindingsQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::finding_card;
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

    let view = Box::new(filter);
    LiveStream::new(
        state.log().clone(),
        state.stopping().clone(),
        view,
        log_id,
        Seq::new(since),
    )
    .into_response()
}

impl LiveView for FindingFilter {
    fn item(&self, event: &LoggedEvent) -> Option<Markup> {
        match event.kind() {
            EventKind::FindingPosted(posted) if self.admits(posted) => {
                Some(finding_card(&posted.finding(event.seq())))
            }
            EventKind::FindingPosted(_) | EventKind::Other(_) | EventKind::Unreadable { .. } => {
                None
            }
        }
    }
}
