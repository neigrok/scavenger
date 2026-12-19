use std::io::ErrorKind;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde::Deserialize;

use crate::error::Error;

#[derive(Parser)]
#[command(
    about = "Keeps the operator's chat with the maintenance bot, for every service to tell and ask through"
)]
pub struct Cli {
    #[arg(
        long,
        env = "MAINTENANCE_CONFIG",
        default_value = "maintenance/maintenance.toml"
    )]
    pub config: PathBuf,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Run maintenance for good: the default")]
    Serve,
    #[command(about = "List the chats that wrote to the bot lately, to find the operator's own")]
    BotChats,
}

// maintenance.toml: the bot and the operator's chat with it. The environment says only where things are, as a
// container's differ: MAINTENANCE_LISTEN, MAINTENANCE_DATABASE, MAINTENANCE_DOCKER and BROKER_CLIENTS
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    bot_token: Option<String>,
    operator_chat: Option<i64>,
    listen: Option<SocketAddr>,
    database: Option<PathBuf>,
    clients: Option<PathBuf>,
    docker: Option<String>,
    project: Option<String>,
}

pub struct Settings {
    path: PathBuf,
    file: ConfigFile,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let unreadable = |reason: String| Error::Config {
            path: path.display().to_string(),
            reason,
        };

        let file = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|error| unreadable(error.to_string()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => ConfigFile::default(),
            Err(error) => return Err(unreadable(error.to_string())),
        };

        Ok(Self {
            path: path.to_owned(),
            file,
        })
    }

    pub fn bot_token(&self) -> Result<String, Error> {
        self.file.bot_token.clone().ok_or_else(|| self.missing("bot_token"))
    }

    // the operator's private chat with the bot: `maintenance bot-chats` lists who wrote to it lately
    pub fn operator_chat(&self) -> Result<i64, Error> {
        self.file.operator_chat.ok_or_else(|| self.missing("operator_chat"))
    }

    pub fn listen(&self) -> Result<SocketAddr, Error> {
        let Ok(from_env) = std::env::var("MAINTENANCE_LISTEN") else {
            return Ok(self.file.listen.unwrap_or(SocketAddr::from(([127, 0, 0, 1], 7702))));
        };

        from_env.parse().map_err(|error| Error::Config {
            path: "MAINTENANCE_LISTEN".to_owned(),
            reason: format!("{from_env:?} is no address: {error}"),
        })
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var("MAINTENANCE_DATABASE").ok().map(PathBuf::from);

        from_env
            .or(self.file.database.clone())
            .unwrap_or_else(|| PathBuf::from("maintenance/data/maintenance.db"))
    }

    // the broker's clients file: a service shows maintenance the token it shows the broker
    pub fn clients(&self) -> PathBuf {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);

        from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"))
    }

    // the Docker engine's read-only proxy, whose containers are watched; without one nothing is
    pub fn docker(&self) -> Option<String> {
        let from_env = std::env::var("MAINTENANCE_DOCKER").ok();

        from_env.or(self.file.docker.clone())
    }

    // the compose project whose containers are watched
    pub fn project(&self) -> String {
        self.file.project.clone().unwrap_or_else(|| "scavenger".to_owned())
    }

    fn missing(&self, key: &'static str) -> Error {
        Error::Missing {
            key,
            path: self.path.display().to_string(),
        }
    }
}
