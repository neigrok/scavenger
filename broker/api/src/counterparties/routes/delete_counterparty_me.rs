use axum::extract::State;
use axum::http::StatusCode;
use broker_actions::counterparties::unregister_counterparty::UnregisterCounterparty;

use crate::api_error::ApiError;
use crate::identity::Caller;
use crate::router::ApiState;

pub async fn delete_counterparty_me(
    State(state): State<ApiState>,
    caller: Caller,
) -> Result<StatusCode, ApiError> {
    UnregisterCounterparty::new(state.store()).run(caller.id()).await?;

    Ok(StatusCode::NO_CONTENT)
}
