use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use clap::Parser;
use clients::clients_file::ClientsFile;
use serde::Deserialize;
use url::Url;

use crate::error::Error;

#[derive(Parser)]
#[command(about = "Answers the broker's research orders, in rounds of orders of its own")]
pub struct Cli {
    #[arg(
        long,
        env = "RESEARCHER_CONFIG",
        default_value = "counterparties/researcher/researcher.toml"
    )]
    pub config: PathBuf,
}

// researcher.toml: the broker and the model. The environment says only where things are, as a container's differ:
// BROKER_URL and BROKER_CLIENTS
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    llm_key: Option<String>,
    model: Option<String>,
    fallback_model: Option<String>,
}

// what the counterparty runs with: a place from the environment first, then researcher.toml, then its default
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

    pub fn broker_url(&self) -> Result<Url, Error> {
        let broker = self.broker();

        Url::parse(&broker).map_err(|error| Error::BrokerUrl {
            broker,
            reason: error.to_string(),
        })
    }

    pub fn clients(&self) -> PathBuf {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);

        from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"))
    }

    pub fn client(&self) -> String {
        self.file.client.clone().unwrap_or_else(|| "researcher".to_owned())
    }

    // the counterparty's token, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let clients = ClientsFile::read(&self.clients())?;
        let token = clients.token(&self.client())?;

        Ok(token.to_owned())
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| Error::Missing {
            key: "llm_key",
            path: self.path.display().to_string(),
        })
    }

    pub fn model(&self) -> String {
        self.file.model.clone().unwrap_or_else(|| "claude-opus-5-5".to_owned())
    }

    pub fn fallback_model(&self) -> String {
        self.file.fallback_model.clone().unwrap_or_else(|| "claude-opus-5".to_owned())
    }
}
