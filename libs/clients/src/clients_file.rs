use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

// infra/clients.toml: every counterparty the broker answers, each with an id and a token. The broker reads it
// whole; every other app reads its own token from it
pub struct ClientsFile {
    path: PathBuf,
    clients: Vec<ClientEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    #[serde(default)]
    client: Vec<ClientEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientEntry {
    id: String,
    token: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientsFileError {
    #[error("can't read {}: {source}", .path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{} isn't a clients file: {reason}", .path.display())]
    Syntax { path: PathBuf, reason: String },
    #[error("{} has no client \"{id}\": add it, then restart the broker", .path.display())]
    Unlisted { path: PathBuf, id: String },
}

impl ClientsFile {
    pub fn read(path: &Path) -> Result<Self, ClientsFileError> {
        let text = fs::read_to_string(path).map_err(|source| ClientsFileError::Read {
            path: path.to_path_buf(),
            source,
        })?;

        let listing: Listing = toml::from_str(&text).map_err(|error| {
            let line = error
                .span()
                .and_then(|span| text.get(..span.start))
                .map(|before| before.matches('\n').count() + 1);
            let reason = match line {
                Some(line) => format!("line {line}: {}", error.message()),
                None => error.message().to_owned(),
            };

            ClientsFileError::Syntax {
                path: path.to_path_buf(),
                reason,
            }
        })?;

        Ok(Self {
            path: path.to_path_buf(),
            clients: listing.client,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn clients(&self) -> &[ClientEntry] {
        &self.clients
    }

    // the token of the client an app acts as
    pub fn token(&self, id: &str) -> Result<&str, ClientsFileError> {
        let Some(client) = self.clients.iter().find(|client| client.id == id) else {
            return Err(ClientsFileError::Unlisted {
                path: self.path.clone(),
                id: id.to_owned(),
            });
        };

        Ok(&client.token)
    }
}

impl ClientEntry {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_gets_its_token_only_once_the_file_lists_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("clients.toml");
        fs::write(
            &path,
            "[[client]]\nid = \"john-doe\"\ntoken = \"john-doe-secret\"\n",
        )
        .unwrap();

        let clients = ClientsFile::read(&path).unwrap();

        assert_eq!(clients.token("john-doe").unwrap(), "john-doe-secret");
        assert_eq!(
            clients.token("jane-doe").err().unwrap().to_string(),
            format!(
                "{} has no client \"jane-doe\": add it, then restart the broker",
                path.display()
            )
        );
    }

    #[test]
    fn a_broken_clients_file_names_the_line_without_echoing_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("clients.toml");
        fs::write(
            &path,
            "[[client]]\nid = \"john-doe\"\ntoken = \"big-secret-that-never-ends\n",
        )
        .unwrap();

        let error = ClientsFile::read(&path).err().unwrap();

        assert_eq!(
            error.to_string(),
            format!(
                "{} isn't a clients file: line 3: invalid basic string, expected `\"`",
                path.display()
            )
        );
    }
}
