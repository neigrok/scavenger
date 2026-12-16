use std::path::{Path, PathBuf};

use clap::Parser;
use clients::clients_file::{ClientsFile, Role};
use reqwest::Url;
use serde::Deserialize;
use shopper_actions::requests::send_request::Cadence;
use shopper_domain::people::{People, Person, TelegramId};
use telegram_bot::bot::Bot;

use crate::error::Error;

#[derive(Parser)]
#[command(
    about = "Serves a few people over Telegram: what they want is looked for, and what fits is shown"
)]
pub struct Cli {
    #[arg(
        long,
        env = "SHOPPER_CONFIG",
        default_value = "seekers/shopper/shopper.toml"
    )]
    pub config: PathBuf,
}

// shopper.toml: its bot, the maintenance bot, the broker, the model and its people. The environment says only
// where things are, as a container's differ: SHOPPER_DATABASE, BROKER_URL and BROKER_CLIENTS
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    bot_token: Option<String>,
    operator_token: Option<String>,
    operator_chat: Option<i64>,
    database: Option<PathBuf>,
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    llm_key: Option<String>,
    cron: Option<String>,
    active_for: Option<String>,
    #[serde(default)]
    person: Vec<PersonIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PersonIn {
    name: String,
    telegram: i64,
}

// the maintenance bot, which hears of the shopper's troubles
pub struct OperatorSettings {
    token: String,
    chat: i64,
}

impl OperatorSettings {
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn chat(&self) -> i64 {
        self.chat
    }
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

    // its own bot: the maintenance bot's chat is read by the finders, and Telegram lets one reader at a time
    pub fn bot_token(&self) -> Result<String, Error> {
        let Some(token) = self.file.bot_token.clone() else {
            return Err(Error::Missing {
                key: "bot_token",
                path: self.path.clone(),
            });
        };

        if self.file.operator_token.as_ref() == Some(&token) {
            return Err(Error::SameBot {
                path: self.path.clone(),
            });
        }

        Ok(token)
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

    pub fn operator(&self) -> Result<Option<OperatorSettings>, Error> {
        let unpaired = |given: &'static str, missing: &'static str| Error::Unpaired {
            given,
            missing,
            path: self.path.clone(),
        };

        match (&self.file.operator_token, self.file.operator_chat) {
            (Some(token), Some(chat)) => Ok(Some(OperatorSettings {
                token: token.clone(),
                chat,
            })),
            (None, None) => Ok(None),
            (Some(_), None) => Err(unpaired("operator_token", "operator_chat")),
            (None, Some(_)) => Err(unpaired("operator_chat", "operator_token")),
        }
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

    // the shopper's token as the broker's seeker, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);
        let clients = from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"));

        let listed = ClientsFile::read(&clients)?;
        let token = listed.token(&self.client(), Role::Seeker)?;

        Ok(token.to_owned())
    }

    // each order outlives the next day's run, so one is always active
    pub fn cadence(&self) -> Cadence {
        let cron = self.file.cron.as_deref().unwrap_or("0 6 * * *");
        let active_for = self.file.active_for.as_deref().unwrap_or("P2D");

        Cadence::new(cron, active_for)
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| Error::Missing {
            key: "llm_key",
            path: self.path.clone(),
        })
    }
}
