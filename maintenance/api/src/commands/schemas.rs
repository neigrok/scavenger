use maintenance_domain::command::Command;
use maintenance_domain::ids::CommandName;
use serde::{Deserialize, Serialize};

use crate::api_error::{ApiError, ErrorCode};
use crate::notes::schemas::fitting;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandIn {
    pub name: String,
    pub about: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandsIn {
    pub commands: Vec<CommandIn>,
}

impl CommandsIn {
    pub fn named(&self) -> Result<Vec<(CommandName, String)>, ApiError> {
        let named = self.commands.iter().map(|command| {
            let name = CommandName::new(&command.name)
                .map_err(|error| ApiError::new(ErrorCode::Invalid, error.to_string()))?;
            fitting("about", &command.about, 200)?;

            Ok((name, command.about.clone()))
        });

        named.collect()
    }
}

#[derive(Serialize)]
pub struct CommandOut {
    name: String,
    about: String,
}

#[derive(Serialize)]
pub struct CommandsOut {
    commands: Vec<CommandOut>,
}

impl From<Vec<Command>> for CommandsOut {
    fn from(commands: Vec<Command>) -> Self {
        let commands = commands.iter().map(|command| CommandOut {
            name: command.name().as_str().to_owned(),
            about: command.about().to_owned(),
        });

        Self {
            commands: commands.collect(),
        }
    }
}
