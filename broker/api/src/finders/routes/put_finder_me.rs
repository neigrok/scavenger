use axum::Json;
use axum::extract::State;
use broker_actions::finders::register_finder::RegisterFinder;
use broker_domain::finder::Profile;

use crate::api_error::{ApiError, ErrorCode};
use crate::finders::schemas::{FinderAsOfOut, FinderIn};
use crate::identity::Finder;
use crate::inputs::JsonBody;
use crate::router::ApiState;

pub async fn put_finder_me(
    State(state): State<ApiState>,
    finder: Finder,
    body: JsonBody,
) -> Result<Json<FinderAsOfOut>, ApiError> {
    let registration: FinderIn = body.read()?;
    let profile = Profile::new(registration.title, registration.description)
        .map_err(|error| ApiError::new(ErrorCode::Invalid, error.to_string()))?;

    let registered = RegisterFinder::new(state.store()).run(finder.client().id(), profile).await?;

    Ok(Json(FinderAsOfOut::from(registered)))
}
