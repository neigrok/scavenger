use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::Parser;
use reqwest::Url;
use serde::Deserialize;

use crate::broker::ids::ClientId;
use crate::startup_error::StartupError;

#[derive(Parser)]
#[command(about = "A seeker console for scavenger's order broker")]
pub struct Config {
    #[arg(long, env = "UI_LISTEN", default_value = "127.0.0.1:7701")]
    pub listen: SocketAddr,

    #[arg(
        long,
        env = "UI_ORIGINS",
        value_delimiter = ',',
        default_value = "http://127.0.0.1:7701,http://localhost:7701"
    )]
    pub origins: Vec<Url>,

    #[arg(long, env = "UI_BROKER", default_value = "http://127.0.0.1:7700")]
    pub broker: Url,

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
    role: Role,
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Seeker,
    Finder,
}

impl Token {
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    pub fn read(clients: &Path, client: &ClientId) -> Result<Token, StartupError> {
        let unreadable = |reason: String| StartupError::Clients {
            path: clients.display().to_string(),
            reason,
        };

        let text = fs::read_to_string(clients)
            .map_err(|error| unreadable(format!("can't be read: {error}")))?;
        let file: ClientsFile = toml::from_str(&text).map_err(|error| {
            let line = error
                .span()
                .and_then(|span| text.get(..span.start))
                .map(|before| before.matches('\n').count() + 1);
            match line {
                Some(line) => unreadable(format!("isn't TOML: line {line}: {}", error.message())),
                None => unreadable(format!("isn't TOML: {}", error.message())),
            }
        })?;

        let Some(entry) = file.client.into_iter().find(|entry| entry.id == client.as_str()) else {
            return Err(unreadable(format!(
                "has no client {}, whom the UI acts as",
                client.as_str()
            )));
        };

        match entry.role {
            Role::Seeker => Ok(Token::new(entry.token)),
            Role::Finder => Err(unreadable(format!(
                "lists {} as a finder, but the UI acts as a seeker",
                client.as_str()
            ))),
        }
    }

    pub fn secret(&self) -> &str {
        &self.0
    }
}
