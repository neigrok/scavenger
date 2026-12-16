use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use clients::clients_file::{ClientsFile, Role};
use serde::Deserialize;

use crate::error::Error;

#[derive(Parser)]
#[command(about = "Finds what the broker's orders ask for on amazon.ae")]
pub struct Cli {
    #[arg(
        long,
        env = "AMAZON_CONFIG",
        default_value = "finders/amazon/amazon.toml"
    )]
    pub config: PathBuf,
}

// amazon.toml: the broker, the model, the browserless client's cookies and solver, and how often the searches
// are run. The environment says only where things are, as a container's differ: AMAZON_DATABASE,
// AMAZON_COOKIES, AMAZON_SOLVER_KEY, BROKER_URL and BROKER_CLIENTS
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    database: Option<PathBuf>,
    cookies: Option<PathBuf>,
    solver_key: Option<String>,
    llm_key: Option<String>,
    order_model: Option<String>,
    fallback_model: Option<String>,
    search_every_minutes: Option<u64>,
}

// what the finder runs with: a place from the environment first, then amazon.toml, then its default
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
        self.file.client.clone().unwrap_or_else(|| "amazon".to_owned())
    }

    // the finder's token, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let clients = ClientsFile::read(&self.clients())?;
        let token = clients.token(&self.client(), Role::Finder)?;

        Ok(token.to_owned())
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var("AMAZON_DATABASE").ok().map(PathBuf::from);

        from_env.or(self.file.database.clone()).unwrap_or_else(|| PathBuf::from("data/amazon.db"))
    }

    // the jar Amazon's challenges fill: kept beside the answers, so a restart needn't buy them again
    pub fn cookies(&self) -> PathBuf {
        let from_env = std::env::var("AMAZON_COOKIES").ok().map(PathBuf::from);

        from_env
            .or(self.file.cookies.clone())
            .unwrap_or_else(|| PathBuf::from("data/amazon-cookies.json"))
    }

    // 2captcha's key, for the image captcha Amazon sometimes shows instead of its click form
    pub fn solver_key(&self) -> Option<String> {
        std::env::var("AMAZON_SOLVER_KEY").ok().or_else(|| self.file.solver_key.clone())
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| Error::Missing {
            key: "llm_key",
            path: self.path.display().to_string(),
        })
    }

    pub fn order_model(&self) -> String {
        self.file.order_model.clone().unwrap_or_else(|| "claude-opus-5-5".to_owned())
    }

    pub fn fallback_model(&self) -> String {
        self.file.fallback_model.clone().unwrap_or_else(|| "claude-sonnet-5-5".to_owned())
    }

    pub fn search_every(&self) -> Duration {
        Duration::from_secs(self.file.search_every_minutes.unwrap_or(60) * 60)
    }
}
