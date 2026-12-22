use axum::Json;
use axum::extract::{Path, State};
use maintenance_actions::questions::ask::{Ask, AskError};
use maintenance_domain::ids::QuestionKey;
use maintenance_domain::question::Question;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::Caller;
use crate::questions::schemas::{QuestionIn, QuestionOut};
use crate::router::ApiState;

// asked again by the same key, it is the same question until its answer is read: shown once, and answered once
pub async fn put_question(
    State(state): State<ApiState>,
    caller: Caller,
    Path(key): Path<String>,
    Json(asked): Json<QuestionIn>,
) -> Result<Json<QuestionOut>, ApiError> {
    let key = QuestionKey::new(&key)
        .map_err(|error| ApiError::new(ErrorCode::BadRequest, error.to_string()))?;
    let form = asked.form()?;
    let question = Question::new(caller.client().clone(), key, &asked.text, form);

    let ask = Ask::new(
        state.questions(),
        state.said(),
        state.batches(),
        state.chat(),
    );
    let kept = ask.run(question).await?;

    Ok(Json(QuestionOut::from(kept)))
}

impl From<AskError> for ApiError {
    fn from(error: AskError) -> Self {
        match error {
            AskError::AskedInAnotherForm { .. } => {
                ApiError::new(ErrorCode::Conflict, error.to_string())
            }
            AskError::Store(error) => ApiError::from(error),
            AskError::Chat(error) => ApiError::from(error),
        }
    }
}
