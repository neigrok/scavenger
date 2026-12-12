use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde::Deserialize;

use crate::startup_error::StartupError;

#[derive(Parser)]
#[command(about = "A seeker console for scavenger's order broker")]
pub struct Config {
    #[arg(long, env = "UI_LISTEN", default_value = "127.0.0.1:7701")]
    pub listen: SocketAddr,

    #[arg(long, env = "UI_BROKER", default_value = "http://127.0.0.1:7700")]
    pub broker: String,

    #[arg(long, env = "UI_CLIENTS", default_value = "infra/clients.toml")]
    pub clients: PathBuf,

    #[arg(long, env = "UI_CLIENT", default_value = "ui-seeker")]
    pub client: String,
}

pub struct Token(String);

#[derive(Deserialize)]
struct ClientsFile {
    client: Vec<ClientEntry>,
}

#[derive(Deserialize)]
struct ClientEntry {
    id: String,
    role: String,
    token: String,
}

impl Token {
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    pub fn read(clients: &Path, client: &str) -> Result<Token, StartupError> {
        let unreadable = |reason: String| StartupError::Clients {
            path: clients.display().to_string(),
            reason,
        };

        let text = fs::read_to_string(clients)
            .map_err(|error| unreadable(format!("can't be read: {error}")))?;
        let file: ClientsFile =
            toml::from_str(&text).map_err(|error| unreadable(format!("isn't TOML: {error}")))?;

        let Some(entry) = file.client.into_iter().find(|entry| entry.id == client) else {
            return Err(unreadable(format!(
                "has no client {client}, whom the UI acts as"
            )));
        };
        if entry.role != "seeker" {
            return Err(unreadable(format!(
                "lists {client} as a {}, but the UI acts as a seeker",
                entry.role
            )));
        }

        Ok(Token::new(entry.token))
    }

    pub fn secret(&self) -> &str {
        &self.0
    }
}
