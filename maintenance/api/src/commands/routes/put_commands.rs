use axum::Json;
use axum::extract::State;
use maintenance_actions::commands::register_commands::{RegisterCommands, RegisterError};
use maintenance_domain::command::CommandsError;

use crate::api_error::{ApiError, ErrorCode};
use crate::commands::schemas::{CommandsIn, CommandsOut};
use crate::identity::Caller;
use crate::router::ApiState;

// the caller's commands as it names them now, in place of those it named before
pub async fn put_commands(
    State(state): State<ApiState>,
    caller: Caller,
    Json(commands): Json<CommandsIn>,
) -> Result<Json<CommandsOut>, ApiError> {
    let named = commands.named()?;

    let registered = RegisterCommands::new(state.commands()).run(caller.client(), &named).await?;

    Ok(Json(CommandsOut::from(registered)))
}

impl From<RegisterError> for ApiError {
    fn from(error: RegisterError) -> Self {
        match error {
            RegisterError::Commands(CommandsError::Taken { .. } | CommandsError::Own(_)) => {
                ApiError::new(ErrorCode::Conflict, error.to_string())
            }
            RegisterError::Commands(CommandsError::Twice(_)) => {
                ApiError::new(ErrorCode::Invalid, error.to_string())
            }
            RegisterError::Store(error) => ApiError::from(error),
        }
    }
}
