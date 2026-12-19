use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use maintenance_actions::notes::tell::Tell;

use crate::api_error::ApiError;
use crate::identity::Caller;
use crate::notes::schemas::{NoteIn, fitting};
use crate::router::ApiState;

pub async fn post_note(
    State(state): State<ApiState>,
    caller: Caller,
    Json(note): Json<NoteIn>,
) -> Result<StatusCode, ApiError> {
    fitting("text", &note.text, 4000)?;

    Tell::new(state.chat()).run(caller.client(), &note.text).await?;

    Ok(StatusCode::NO_CONTENT)
}
