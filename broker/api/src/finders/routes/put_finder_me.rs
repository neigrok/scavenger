use axum::Json;
use axum::extract::State;
use broker_actions::finders::register_finder::{RegisterFinder, RegisterFinderError};
use broker_domain::finder::Profile;

use crate::api_error::{ApiError, ErrorCode};
use crate::finders::schemas::{FinderAsOfOut, FinderIn};
use crate::identity::FinderCaller;
use crate::inputs::JsonBody;
use crate::router::ApiState;
use crate::wire::TextIn;

pub async fn put_finder_me(
    State(state): State<ApiState>,
    finder: FinderCaller,
    body: JsonBody,
) -> Result<Json<FinderAsOfOut>, ApiError> {
    let registration: FinderIn = body.read()?;
    let profile = Profile::new(
        registration.title.into_string(),
        registration.description.map(TextIn::into_string),
    );

    let registered = RegisterFinder::new(state.store()).run(finder.client().id(), profile).await?;

    Ok(Json(FinderAsOfOut::from(registered)))
}

impl From<RegisterFinderError> for ApiError {
    fn from(error: RegisterFinderError) -> Self {
        match error {
            RegisterFinderError::Profile(error) => {
                ApiError::new(ErrorCode::Invalid, error.to_string())
            }
            RegisterFinderError::Store(error) => ApiError::from(error),
        }
    }
}
