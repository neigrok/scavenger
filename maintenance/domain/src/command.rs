use std::collections::BTreeSet;

use thiserror::Error;

use crate::ids::{ClientId, CommandName};

// a command the operator may write, as /status, and the client it goes to
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    name: CommandName,
    client: ClientId,
    about: String,
}

impl Command {
    pub fn new(name: CommandName, client: ClientId, about: &str) -> Self {
        Self {
            name,
            client,
            about: about.to_owned(),
        }
    }

    pub fn name(&self) -> &CommandName {
        &self.name
    }

    pub fn client(&self) -> &ClientId {
        &self.client
    }

    pub fn about(&self) -> &str {
        &self.about
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum CommandsError {
    #[error("/{name} is {client}'s already")]
    Taken { name: CommandName, client: ClientId },
    #[error("/{0} is the bot's own")]
    Own(CommandName),
    #[error("/{0} is named twice")]
    Twice(CommandName),
}

// every command the operator may write, none twice
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commands {
    commands: Vec<Command>,
}

impl Commands {
    // the bot answers these itself, with every command it knows
    const OWN: [&'static str; 2] = ["help", "start"];

    pub fn new(commands: Vec<Command>) -> Self {
        Self { commands }
    }

    pub fn all(&self) -> &[Command] {
        &self.commands
    }

    pub fn is_own(name: &str) -> bool {
        Self::OWN.contains(&name)
    }

    pub fn find(&self, name: &str) -> Option<&Command> {
        self.commands.iter().find(|command| command.name.as_str() == name)
    }

    // a client's commands as it names them now, in place of those it named before
    pub fn registered(
        &self,
        client: &ClientId,
        named: &[(CommandName, String)],
    ) -> Result<Vec<Command>, CommandsError> {
        let mut seen = BTreeSet::new();

        for (name, _) in named {
            if Self::is_own(name.as_str()) {
                return Err(CommandsError::Own(name.clone()));
            }

            if !seen.insert(name) {
                return Err(CommandsError::Twice(name.clone()));
            }

            let others = self.commands.iter().filter(|command| command.client != *client);
            if let Some(taken) = others.into_iter().find(|command| command.name == *name) {
                return Err(CommandsError::Taken {
                    name: name.clone(),
                    client: taken.client.clone(),
                });
            }
        }

        let commands =
            named.iter().map(|(name, about)| Command::new(name.clone(), client.clone(), about));

        Ok(commands.collect())
    }

    // what the bot answers /help with
    pub fn help(&self) -> String {
        if self.commands.is_empty() {
            return "No service has named a command yet.".to_owned();
        }

        let lines = self
            .commands
            .iter()
            .map(|command| format!("/{} — {} ({})", command.name, command.about, command.client));

        lines.collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str]) -> Vec<(CommandName, String)> {
        names.iter().map(|name| (CommandName::new(name).unwrap(), format!("does {name}"))).collect()
    }

    #[test]
    fn a_client_names_its_commands_anew_but_never_one_that_is_anothers_or_the_bots() {
        let telegram = ClientId::new("telegram");
        let shopper = ClientId::new("shopper");
        let commands = Commands::new(
            Commands::default().registered(&telegram, &named(&["status", "search"])).unwrap(),
        );

        let renamed = commands.registered(&telegram, &named(&["status", "sign_out"])).unwrap();
        let taken = commands.registered(&shopper, &named(&["people", "status"]));
        let own = commands.registered(&shopper, &named(&["help"]));
        let twice = commands.registered(&shopper, &named(&["people", "people"]));

        assert_eq!(
            renamed.iter().map(|command| command.name().as_str()).collect::<Vec<_>>(),
            ["status", "sign_out"]
        );
        assert_eq!(
            taken,
            Err(CommandsError::Taken {
                name: CommandName::new("status").unwrap(),
                client: telegram,
            })
        );
        assert_eq!(
            own,
            Err(CommandsError::Own(CommandName::new("help").unwrap()))
        );
        assert_eq!(
            twice,
            Err(CommandsError::Twice(CommandName::new("people").unwrap()))
        );
        assert_eq!(
            commands.help(),
            "/status — does status (telegram)\n/search — does search (telegram)"
        );
    }
}
