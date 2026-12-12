use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use crate::live::live_stream::LiveStream;
use crate::routes::inputs::{FindingsQueryIn, LiveResume, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::FindingCards;
use crate::views::trouble::trouble;

pub async fn get_live_findings(
    State(state): State<UiState>,
    resume: LiveResume,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Response {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let detail = error.to_string();
            return trouble(
                StatusCode::BAD_REQUEST,
                "This address can't be read",
                &detail,
            );
        }
    };

    let view = Box::new(FindingCards::new(filter));
    LiveStream::new(
        state.log().clone(),
        state.stopping().clone(),
        view,
        resume.log_id,
        resume.since,
    )
    .into_response()
}
