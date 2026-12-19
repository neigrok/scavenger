use maintenance_domain::command::{Command, Commands, CommandsError};
use maintenance_domain::ids::{ClientId, CommandName};

use crate::repositories::{CommandRepository, StoreError};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegisterError {
    #[error(transparent)]
    Commands(#[from] CommandsError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// a client's commands as it names them now, in place of those it named before
pub struct RegisterCommands<'a> {
    commands: &'a dyn CommandRepository,
}

impl<'a> RegisterCommands<'a> {
    pub fn new(commands: &'a dyn CommandRepository) -> Self {
        Self { commands }
    }

    pub async fn run(
        &self,
        client: &ClientId,
        named: &[(CommandName, String)],
    ) -> Result<Vec<Command>, RegisterError> {
        let known = Commands::new(self.commands.all().await?);
        let registered = known.registered(client, named)?;

        self.commands.put(client, &registered).await?;

        Ok(registered)
    }
}
