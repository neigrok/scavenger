use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clients::clients_file::ClientsFile;
use serde::Deserialize;
use used_cars_domain::market::Market;

use crate::serving::Error;

// a counterparty's toml: the broker, the model and how often the site is read. The environment says only where things
// are, as a container's differ: <MARKET>_DATABASE, BROKER_URL and BROKER_CLIENTS
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    database: Option<PathBuf>,
    llm_key: Option<String>,
    order_model: Option<String>,
    fallback_model: Option<String>,
    walk_every_minutes: Option<u64>,
    access: Option<BTreeMap<String, String>>,
}

// what the counterparty runs with: a place from the environment first, then its toml, then its default
pub struct Settings {
    market: Market,
    path: PathBuf,
    file: SettingsFile,
}

impl Settings {
    pub fn read(path: &Path, market: Market) -> Result<Self, Error> {
        let unreadable = |reason: String| Error::Config {
            path: path.display().to_string(),
            reason,
        };

        let file = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|error| unreadable(error.to_string()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => SettingsFile::default(),
            Err(error) => return Err(unreadable(error.to_string())),
        };

        Ok(Self {
            market,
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
        self.file.client.clone().unwrap_or_else(|| self.market.key())
    }

    // the counterparty's token, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let clients = ClientsFile::read(&self.clients())?;
        let token = clients.token(&self.client())?;

        Ok(token.to_owned())
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var(format!("{}_DATABASE", self.market.key().to_uppercase()))
            .ok()
            .map(PathBuf::from);

        from_env
            .or(self.file.database.clone())
            .unwrap_or_else(|| PathBuf::from(format!("data/{}.db", self.market.key())))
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

    // the headers a site that challenges strangers agreed to know us by. None are asked for a site let in by its address
    // alone, but its toml says so with an empty table, so nothing asks a site that agreed to nothing
    pub fn access(&self) -> Result<Vec<(String, String)>, Error> {
        let headers = self.file.access.clone().ok_or_else(|| Error::Missing {
            key: "[access]",
            path: self.path.display().to_string(),
        })?;

        Ok(headers.into_iter().collect())
    }

    pub fn walk_every(&self) -> Duration {
        Duration::from_secs(self.file.walk_every_minutes.unwrap_or(60) * 60)
    }
}
