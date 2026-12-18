use axum::Json;
use axum::extract::State;
use broker_actions::counterparties::register_counterparty::{
    RegisterCounterparty, RegisterCounterpartyError,
};
use broker_domain::counterparty::Profile;

use crate::api_error::{ApiError, ErrorCode};
use crate::counterparties::schemas::{CounterpartyAsOfOut, CounterpartyIn};
use crate::identity::Caller;
use crate::inputs::JsonBody;
use crate::router::ApiState;
use crate::wire::TextIn;

pub async fn put_counterparty_me(
    State(state): State<ApiState>,
    caller: Caller,
    body: JsonBody,
) -> Result<Json<CounterpartyAsOfOut>, ApiError> {
    let registration: CounterpartyIn = body.read()?;
    let profile = Profile::new(
        registration.title.into_string(),
        registration.description.map(TextIn::into_string),
    );

    let registered = RegisterCounterparty::new(state.store()).run(caller.id(), profile).await?;

    Ok(Json(CounterpartyAsOfOut::from(registered)))
}

impl From<RegisterCounterpartyError> for ApiError {
    fn from(error: RegisterCounterpartyError) -> Self {
        match error {
            RegisterCounterpartyError::Profile(error) => {
                ApiError::new(ErrorCode::Invalid, error.to_string())
            }
            RegisterCounterpartyError::Store(error) => ApiError::from(error),
        }
    }
}
