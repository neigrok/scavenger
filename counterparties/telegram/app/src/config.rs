use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use clients::clients_file::ClientsFile;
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
        default_value = "counterparties/telegram/telegram.toml",
        global = true
    )]
    pub config: PathBuf,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Run the counterparty for good: the default")]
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

// telegram.toml: the account, its bot, the chats to watch and the broker. The environment says only where
// things are, as a container's differ: TELEGRAM_SESSION, TELEGRAM_DATABASE, BROKER_URL and BROKER_CLIENTS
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
    market_days: Option<u32>,
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    llm_key: Option<String>,
    ad_model: Option<String>,
    order_model: Option<String>,
    fallback_model: Option<String>,
}

// what the counterparty runs with: a place from the environment first, then telegram.toml, then its default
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
        self.file.api_id.ok_or_else(|| self.missing("api_id"))
    }

    pub fn api_hash(&self) -> Result<String, Error> {
        self.file.api_hash.clone().ok_or_else(|| self.missing("api_hash"))
    }

    pub fn bot_token(&self) -> Result<String, Error> {
        self.file.bot_token.clone().ok_or_else(|| self.missing("bot_token"))
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| self.missing("llm_key"))
    }

    pub fn operator_chat(&self) -> Result<i64, Error> {
        self.file.operator_chat.ok_or_else(|| Error::NoOperatorChat {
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
        self.file.horizon_days.unwrap_or(10)
    }

    pub fn market_days(&self) -> u32 {
        self.file.market_days.unwrap_or(90)
    }

    pub fn broker(&self) -> String {
        let from_env = std::env::var("BROKER_URL").ok();

        from_env.or(self.file.broker.clone()).unwrap_or_else(|| "http://127.0.0.1:7700".to_owned())
    }

    pub fn client(&self) -> String {
        self.file.client.clone().unwrap_or_else(|| "telegram".to_owned())
    }

    pub fn clients(&self) -> PathBuf {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);

        from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"))
    }

    // the counterparty's token, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let clients = ClientsFile::read(&self.clients())?;
        let token = clients.token(&self.client())?;

        Ok(token.to_owned())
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

    fn missing(&self, key: &'static str) -> Error {
        Error::Missing {
            key,
            path: self.path.display().to_string(),
        }
    }
}
