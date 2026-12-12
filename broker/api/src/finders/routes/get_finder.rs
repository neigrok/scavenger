use axum::Json;
use axum::extract::{Path, State};
use broker_actions::finders::get_finder::GetFinder;
use broker_domain::client::ClientId;

use crate::api_error::{ApiError, ErrorCode};
use crate::finders::schemas::FinderAsOfOut;
use crate::router::ApiState;

pub async fn get_finder(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<FinderAsOfOut>, ApiError> {
    let id = ClientId::new(id);

    let Some(finder) = GetFinder::new(state.store()).run(&id).await? else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no finder {}", id.as_str()),
        ));
    };

    Ok(Json(FinderAsOfOut::from(finder)))
}
