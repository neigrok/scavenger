use std::path::{Path, PathBuf};

use clap::Parser;
use clients::clients_file::ClientsFile;
use reqwest::Url;
use serde::Deserialize;
use shopper_actions::tasks::task_agent::Buyer;
use shopper_domain::people::{People, Person, TelegramId};
use telegram_bot::bot::Bot;

use crate::error::Error;

#[derive(Parser)]
#[command(
    about = "Serves a few people over Telegram: what they are after is looked for, and the best few are brought"
)]
pub struct Cli {
    #[arg(
        long,
        env = "SHOPPER_CONFIG",
        default_value = "counterparties/shopper/shopper.toml"
    )]
    pub config: PathBuf,
}

// shopper.toml: its bot, the broker, the model and its people. The environment says only where things are, as a
// container's differ: SHOPPER_DATABASE, TELEGRAM_API, BROKER_URL, MAINTENANCE_URL and BROKER_CLIENTS
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    bot_token: Option<String>,
    telegram: Option<String>,
    database: Option<PathBuf>,
    broker: Option<String>,
    maintenance: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    llm_key: Option<String>,
    #[serde(default)]
    chat: AgentIn,
    #[serde(default)]
    task: TaskIn,
    #[serde(default)]
    person: Vec<PersonIn>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AgentIn {
    model: Option<String>,
    effort: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TaskIn {
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    buyer: BuyerIn,
}

#[derive(Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum BuyerIn {
    #[default]
    Ranking,
    Choosing,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PersonIn {
    name: String,
    telegram: i64,
}

pub struct Settings {
    path: String,
    file: ConfigFile,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let unreadable = |reason: String| Error::Config {
            path: path.display().to_string(),
            reason,
        };

        let text = std::fs::read_to_string(path).map_err(|error| unreadable(error.to_string()))?;

        // a line that doesn't read is named by its number alone: it may hold a token or someone's id
        let file = toml::from_str(&text).map_err(|error: toml::de::Error| match error.span() {
            Some(span) => {
                let line = text[..span.start].matches('\n').count() + 1;
                unreadable(format!("line {line} doesn't read as the example's"))
            }
            None => unreadable("it doesn't read as the example does".to_owned()),
        })?;

        Ok(Self {
            path: path.display().to_string(),
            file,
        })
    }

    pub fn bot_token(&self) -> Result<String, Error> {
        self.file.bot_token.clone().ok_or_else(|| Error::Missing {
            key: "bot_token",
            path: self.path.clone(),
        })
    }

    // where the Bot API is: Telegram's own, or a coordinator's that several shoppers share one bot through
    pub fn telegram(&self) -> String {
        let from_env = std::env::var("TELEGRAM_API").ok();

        from_env.or(self.file.telegram.clone()).unwrap_or_else(|| Bot::API.to_owned())
    }

    // the Telegram account that is the bot, as its token names it
    pub fn bot_account(&self) -> Result<TelegramId, Error> {
        let token = self.bot_token()?;

        let Some(account) = Bot::new(&token).id() else {
            return Err(Error::Token {
                path: self.path.clone(),
            });
        };

        Ok(TelegramId::new(account.value()))
    }

    // the service that keeps the operator's chat, shown the token the broker is
    pub fn maintenance(&self) -> String {
        let from_env = std::env::var("MAINTENANCE_URL").ok();

        from_env
            .or(self.file.maintenance.clone())
            .unwrap_or_else(|| "http://127.0.0.1:7702".to_owned())
    }

    pub fn people(&self) -> Result<People, Error> {
        let persons = self
            .file
            .person
            .iter()
            .map(|person| Person::new(&person.name, TelegramId::new(person.telegram)))
            .collect();

        People::new(persons).map_err(|error| Error::People {
            path: self.path.clone(),
            error,
        })
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var("SHOPPER_DATABASE").ok().map(PathBuf::from);

        from_env.or(self.file.database.clone()).unwrap_or_else(|| PathBuf::from("data/shopper.db"))
    }

    pub fn broker(&self) -> Result<Url, Error> {
        let from_env = std::env::var("BROKER_URL").ok();
        let broker = from_env
            .or(self.file.broker.clone())
            .unwrap_or_else(|| "http://127.0.0.1:7700".to_owned());

        Url::parse(&broker).map_err(|error| Error::BrokerUrl {
            broker,
            reason: error.to_string(),
        })
    }

    pub fn client(&self) -> String {
        self.file.client.clone().unwrap_or_else(|| "shopper".to_owned())
    }

    // the shopper's token as the broker's owner, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);
        let clients = from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"));

        let listed = ClientsFile::read(&clients)?;
        let token = listed.token(&self.client())?;

        Ok(token.to_owned())
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| Error::Missing {
            key: "llm_key",
            path: self.path.clone(),
        })
    }

    pub fn chat_model(&self) -> String {
        self.file.chat.model.clone().unwrap_or_else(|| "claude-opus-5-6".to_owned())
    }

    pub fn chat_effort(&self) -> String {
        self.file.chat.effort.clone().unwrap_or_else(|| "low".to_owned())
    }

    pub fn task_model(&self) -> String {
        self.file.task.model.clone().unwrap_or_else(|| "claude-opus-5-6".to_owned())
    }

    pub fn task_effort(&self) -> String {
        self.file.task.effort.clone().unwrap_or_else(|| "medium".to_owned())
    }

    // who buys what is asked for from now on. A task goes on with whoever began it
    pub fn buyer(&self) -> Buyer {
        match self.file.task.buyer {
            BuyerIn::Ranking => Buyer::Ranking,
            BuyerIn::Choosing => Buyer::Choosing,
        }
    }

    // the skills live beside the config: a page each, its first line a description
    pub fn skills(&self) -> PathBuf {
        Path::new(&self.path).parent().unwrap_or_else(|| Path::new("")).join("skills")
    }
}
