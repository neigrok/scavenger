use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use counterparty::placing::http_broker::{HttpBroker, Token};
use counterparty::placing::ids::ClientId;
use counterparty::placing::port;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::error::Error;

// which broker scout asks, and as whom. It is kept once for the whole computer, so a copied executable needs no setup
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    broker: String,
    client: String,
    token: String,
}

impl Connection {
    pub fn new(broker: &Url, client: &str, token: &str) -> Self {
        Self {
            broker: broker.to_string(),
            client: client.to_owned(),
            token: token.to_owned(),
        }
    }

    pub fn default_path() -> Result<PathBuf, Error> {
        let Some(home) = std::env::home_dir() else {
            return Err(Error::Homeless("you have no home folder".to_owned()));
        };

        Ok(home.join(".config/scout/connection.toml"))
    }

    pub fn read(path: &Path) -> Result<Self, Error> {
        let bad = |reason: String| Error::BadConnection {
            path: path.to_path_buf(),
            reason,
        };
        if !path.exists() {
            return Err(Error::NotConnected {
                path: path.to_path_buf(),
            });
        }

        let text = fs::read_to_string(path).map_err(|error| bad(error.to_string()))?;

        // the reason leaves out the line it stands on, which may be the token's
        toml::from_str(&text).map_err(|error| bad(error.message().to_owned()))
    }

    // the file holds the token, so nobody else may read it, not even while it is written
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        let unwritable = |reason: String| Error::Unwritable {
            path: path.to_path_buf(),
            reason,
        };
        let text = toml::to_string(self).map_err(|error| unwritable(error.to_string()))?;
        let new = path.with_extension("new");

        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|error| unwritable(error.to_string()))?;
        }
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&new)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .and_then(|()| fs::rename(&new, path))
            .map_err(|error| unwritable(error.to_string()))
    }

    pub fn broker(&self) -> Result<HttpBroker, Error> {
        let url = Url::parse(&self.broker)
            .map_err(|error| Error::Terms(format!("the broker's address: {error}")))?;
        let connection = port::Connection::new(url, ClientId::new(self.client.clone()));

        Ok(HttpBroker::new(connection, Token::new(self.token.clone()))?)
    }
}
