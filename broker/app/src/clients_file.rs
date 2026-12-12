use std::fs;
use std::path::{Path, PathBuf};

use broker_api::{Clients, ClientsError, Token};
use broker_domain::client::{Client, ClientId, Role};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientsFile {
    #[serde(default)]
    client: Vec<ClientEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientEntry {
    id: String,
    role: RoleEntry,
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RoleEntry {
    Seeker,
    Finder,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientsFileError {
    #[error("can't read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} isn't a clients file: {source}")]
    Syntax {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{path}: {source}")]
    Clients { path: PathBuf, source: ClientsError },
}

impl ClientsFile {
    pub fn read(path: &Path) -> Result<Clients, ClientsFileError> {
        let text = fs::read_to_string(path).map_err(|source| ClientsFileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let file: ClientsFile =
            toml::from_str(&text).map_err(|source| ClientsFileError::Syntax {
                path: path.to_path_buf(),
                source,
            })?;

        let entries = file
            .client
            .into_iter()
            .map(|entry| {
                let role = match entry.role {
                    RoleEntry::Seeker => Role::Seeker,
                    RoleEntry::Finder => Role::Finder,
                };
                let client = Client::new(ClientId::new(entry.id), role);

                (Token::new(entry.token), client)
            })
            .collect();

        Clients::new(entries).map_err(|source| ClientsFileError::Clients {
            path: path.to_path_buf(),
            source,
        })
    }
}
