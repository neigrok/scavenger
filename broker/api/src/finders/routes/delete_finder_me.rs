use axum::extract::State;
use axum::http::StatusCode;
use broker_actions::finders::unregister_finder::UnregisterFinder;

use crate::api_error::ApiError;
use crate::identity::FinderCaller;
use crate::router::ApiState;

pub async fn delete_finder_me(
    State(state): State<ApiState>,
    finder: FinderCaller,
) -> Result<StatusCode, ApiError> {
    UnregisterFinder::new(state.store()).run(finder.client().id()).await?;

    Ok(StatusCode::NO_CONTENT)
}
