use axum::Json;
use axum::extract::{Path, State};
use broker_actions::counterparties::get_counterparty::GetCounterparty;
use broker_domain::client::ClientId;

use crate::api_error::{ApiError, ErrorCode};
use crate::counterparties::schemas::CounterpartyAsOfOut;
use crate::router::ApiState;

pub async fn get_counterparty(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<CounterpartyAsOfOut>, ApiError> {
    let no_counterparty = ApiError::new(ErrorCode::NotFound, format!("no counterparty {id}"));
    let Ok(id) = ClientId::parse(&id) else {
        return Err(no_counterparty);
    };

    let Some(counterparty) = GetCounterparty::new(state.store()).run(&id).await? else {
        return Err(no_counterparty);
    };

    Ok(Json(CounterpartyAsOfOut::from(counterparty)))
}
