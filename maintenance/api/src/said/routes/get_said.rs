use axum::Json;
use axum::extract::{Query, State};
use maintenance_actions::said::read_said::ReadSaid;

use crate::api_error::ApiError;
use crate::identity::Caller;
use crate::router::ApiState;
use crate::said::schemas::{SaidListOut, SaidQueryIn};

// what the operator said to the caller and it hasn't forgotten, oldest first; with a wait, it is waited for
pub async fn get_said(
    State(state): State<ApiState>,
    caller: Caller,
    Query(query): Query<SaidQueryIn>,
) -> Result<Json<SaidListOut>, ApiError> {
    let page = query.page()?;
    let wait = query.wait()?;

    let said = ReadSaid::new(state.said(), state.bell()).run(caller.client(), page, wait).await?;

    Ok(Json(SaidListOut::from(said)))
}
