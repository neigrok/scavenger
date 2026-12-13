use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde::Deserialize;

use crate::error::Error;

#[derive(Parser)]
#[command(
    about = "Mirrors Telegram flea-market chats and finds what the broker's orders ask for in them"
)]
pub struct Cli {
    #[arg(
        long,
        env = "TELEGRAM_CONFIG",
        default_value = "finders/telegram/telegram.toml",
        global = true
    )]
    pub config: PathBuf,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Run the finder for good: the default")]
    Watch,

    #[command(about = "Find mirrored posts by their words, newest first")]
    Search {
        words: String,

        #[arg(long, default_value_t = 20)]
        limit: u32,
    },

    #[command(about = "List the chats that wrote to the bot lately, to find the operator's own")]
    BotChats,
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::Watch => "watch",
            Command::Search { .. } => "search",
            Command::BotChats => "bot-chats",
        }
    }
}

// telegram.toml: the account, its bot, the chats to watch and the broker. Secrets may come from the
// environment instead, as a container gets them
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    api_id: Option<i32>,
    api_hash: Option<String>,
    session: Option<PathBuf>,
    database: Option<PathBuf>,
    bot_token: Option<String>,
    #[serde(alias = "notify_chat")]
    operator_chat: Option<i64>,
    chats: Option<Vec<String>>,
    region: Option<String>,
    horizon_days: Option<u32>,
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    llm_key: Option<String>,
    ad_model: Option<String>,
    order_model: Option<String>,
    fallback_model: Option<String>,
}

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

// what the finder runs with, each value from the environment first, then telegram.toml, then its default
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

    pub fn api_id(&self) -> Result<i32, Error> {
        let from_env = std::env::var("TELEGRAM_API_ID").ok().and_then(|id| id.parse().ok());

        from_env.or(self.file.api_id).ok_or_else(|| self.missing("api_id", "TELEGRAM_API_ID"))
    }

    pub fn api_hash(&self) -> Result<String, Error> {
        self.secret(self.file.api_hash.clone(), "api_hash", "TELEGRAM_API_HASH")
    }

    pub fn bot_token(&self) -> Result<String, Error> {
        self.secret(
            self.file.bot_token.clone(),
            "bot_token",
            "TELEGRAM_BOT_TOKEN",
        )
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.secret(self.file.llm_key.clone(), "llm_key", "TELEGRAM_LLM_KEY")
    }

    pub fn operator_chat(&self) -> Result<i64, Error> {
        let from_env =
            std::env::var("TELEGRAM_OPERATOR_CHAT").ok().and_then(|chat| chat.parse().ok());

        from_env.or(self.file.operator_chat).ok_or_else(|| Error::NoOperatorChat {
            path: self.path.display().to_string(),
        })
    }

    pub fn chats(&self) -> Result<Vec<String>, Error> {
        let chats = self.file.chats.clone().unwrap_or_default();

        if chats.is_empty() {
            return Err(Error::NoChats {
                path: self.path.display().to_string(),
            });
        }

        Ok(chats)
    }

    pub fn session(&self) -> PathBuf {
        let from_env = std::env::var("TELEGRAM_SESSION").ok().map(PathBuf::from);

        from_env
            .or(self.file.session.clone())
            .unwrap_or_else(|| PathBuf::from("data/telegram.session"))
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var("TELEGRAM_DATABASE").ok().map(PathBuf::from);

        from_env.or(self.file.database.clone()).unwrap_or_else(|| PathBuf::from("data/telegram.db"))
    }

    pub fn region(&self) -> String {
        self.file.region.clone().unwrap_or_else(|| "the UAE".to_owned())
    }

    pub fn horizon_days(&self) -> u32 {
        self.file.horizon_days.unwrap_or(14)
    }

    pub fn broker(&self) -> String {
        let from_env = std::env::var("BROKER_URL").ok();

        from_env.or(self.file.broker.clone()).unwrap_or_else(|| "http://127.0.0.1:7700".to_owned())
    }

    pub fn client(&self) -> String {
        self.file.client.clone().unwrap_or_else(|| "telegram".to_owned())
    }

    // the finder's token, as the broker knows it: from the environment, or from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        if let Ok(token) = std::env::var("BROKER_TOKEN") {
            return Ok(token);
        }

        let clients =
            self.file.clients.clone().unwrap_or_else(|| PathBuf::from("infra/clients.toml"));
        let client = self.client();
        let unreadable = |reason: String| Error::Clients {
            path: clients.display().to_string(),
            reason,
        };

        let text =
            std::fs::read_to_string(&clients).map_err(|error| unreadable(error.to_string()))?;
        let file =
            toml::from_str::<ClientsFile>(&text).map_err(|error| unreadable(error.to_string()))?;

        let Some(entry) = file.client.into_iter().find(|entry| entry.id == client) else {
            return Err(unreadable(format!(
                "has no client \"{client}\": add it with role \"finder\" and restart the broker"
            )));
        };

        if entry.role != "finder" {
            return Err(unreadable(format!(
                "lists \"{client}\" as a {}, but it finds",
                entry.role
            )));
        }

        Ok(entry.token)
    }

    pub fn ad_model(&self) -> String {
        self.file.ad_model.clone().unwrap_or_else(|| "claude-haiku-5-5".to_owned())
    }

    pub fn order_model(&self) -> String {
        self.file.order_model.clone().unwrap_or_else(|| "claude-opus-5-5".to_owned())
    }

    pub fn fallback_model(&self) -> String {
        self.file.fallback_model.clone().unwrap_or_else(|| "claude-sonnet-5-5".to_owned())
    }

    fn secret(
        &self,
        kept: Option<String>,
        key: &'static str,
        variable: &'static str,
    ) -> Result<String, Error> {
        std::env::var(variable).ok().or(kept).ok_or_else(|| self.missing(key, variable))
    }

    fn missing(&self, key: &'static str, variable: &'static str) -> Error {
        Error::Missing {
            key,
            variable,
            path: self.path.display().to_string(),
        }
    }
}
