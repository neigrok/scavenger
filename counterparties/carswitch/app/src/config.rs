use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use clients::clients_file::ClientsFile;
use serde::Deserialize;

use crate::error::Error;

#[derive(Parser)]
#[command(about = "Finds the used cars the broker's orders ask for on carswitch.com")]
pub struct Cli {
    #[arg(
        long,
        env = "CARSWITCH_CONFIG",
        default_value = "counterparties/carswitch/carswitch.toml"
    )]
    pub config: PathBuf,
}

// carswitch.toml: the broker, the model, the browser and how often the site is read. The environment says
// only where things are, as a container's differ: CARSWITCH_DATABASE, CARSWITCH_CHROME, BROKER_URL and
// BROKER_CLIENTS
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    database: Option<PathBuf>,
    llm_key: Option<String>,
    order_model: Option<String>,
    fallback_model: Option<String>,
    two_captcha_key: Option<String>,
    chrome: Option<PathBuf>,
    headless: Option<bool>,
    latest_every_minutes: Option<u64>,
    hot_every_minutes: Option<u64>,
    walk_every_hours: Option<u64>,
}

// what the counterparty runs with: a place from the environment first, then carswitch.toml, then its default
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

    pub fn broker(&self) -> String {
        let from_env = std::env::var("BROKER_URL").ok();

        from_env.or(self.file.broker.clone()).unwrap_or_else(|| "http://127.0.0.1:7700".to_owned())
    }

    pub fn clients(&self) -> PathBuf {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);

        from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"))
    }

    pub fn client(&self) -> String {
        self.file.client.clone().unwrap_or_else(|| "carswitch".to_owned())
    }

    // the counterparty's token, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let clients = ClientsFile::read(&self.clients())?;
        let token = clients.token(&self.client())?;

        Ok(token.to_owned())
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var("CARSWITCH_DATABASE").ok().map(PathBuf::from);

        from_env
            .or(self.file.database.clone())
            .unwrap_or_else(|| PathBuf::from("data/carswitch.db"))
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| Error::Missing {
            key: "llm_key",
            path: self.path.display().to_string(),
        })
    }

    pub fn order_model(&self) -> String {
        self.file.order_model.clone().unwrap_or_else(|| "claude-opus-5-6".to_owned())
    }

    pub fn fallback_model(&self) -> String {
        self.file.fallback_model.clone().unwrap_or_else(|| "claude-sonnet-5-6".to_owned())
    }

    // 2Captcha's key, for the walls the browser can't clear: without one, such a page stays unread
    pub fn two_captcha_key(&self) -> Option<String> {
        self.file.two_captcha_key.clone()
    }

    pub fn chrome(&self) -> Option<PathBuf> {
        let from_env = std::env::var("CARSWITCH_CHROME").ok().map(PathBuf::from);

        from_env.or(self.file.chrome.clone())
    }

    pub fn headless(&self) -> bool {
        self.file.headless.unwrap_or(true)
    }

    pub fn latest_every(&self) -> Duration {
        Duration::from_secs(self.file.latest_every_minutes.unwrap_or(5) * 60)
    }

    pub fn hot_every(&self) -> Duration {
        Duration::from_secs(self.file.hot_every_minutes.unwrap_or(30) * 60)
    }

    pub fn walk_every(&self) -> Duration {
        Duration::from_secs(self.file.walk_every_hours.unwrap_or(24) * 3600)
    }
}
