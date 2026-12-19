use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use maintenance_actions::notes::show_code::ShowCode;

use crate::api_error::ApiError;
use crate::identity::Caller;
use crate::notes::schemas::{CodeIn, fitting};
use crate::router::ApiState;

pub async fn post_code(
    State(state): State<ApiState>,
    caller: Caller,
    Json(code): Json<CodeIn>,
) -> Result<StatusCode, ApiError> {
    fitting("link", &code.link, 2000)?;
    fitting("caption", &code.caption, 900)?;

    ShowCode::new(state.chat()).run(caller.client(), &code.link, &code.caption).await?;

    Ok(StatusCode::NO_CONTENT)
}
