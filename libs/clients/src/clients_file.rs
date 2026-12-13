use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

// infra/clients.toml: everyone the broker answers, each with an id, a role and a token. The broker reads it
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
    role: Role,
    token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Seeker,
    Finder,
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
    #[error(
        "{} has no client \"{id}\": add it with role \"{}\", then restart the broker",
        .path.display(),
        .role.name()
    )]
    Unlisted {
        path: PathBuf,
        id: String,
        role: Role,
    },
    #[error(
        "{} lists \"{id}\" as a {}, but it acts as a {}",
        .path.display(),
        .listed.name(),
        .acting.name()
    )]
    Miscast {
        path: PathBuf,
        id: String,
        listed: Role,
        acting: Role,
    },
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

    // the token of the client an app acts as, once the file agrees on what that client does
    pub fn token(&self, id: &str, acting: Role) -> Result<&str, ClientsFileError> {
        let Some(client) = self.clients.iter().find(|client| client.id == id) else {
            return Err(ClientsFileError::Unlisted {
                path: self.path.clone(),
                id: id.to_owned(),
                role: acting,
            });
        };

        if client.role != acting {
            return Err(ClientsFileError::Miscast {
                path: self.path.clone(),
                id: id.to_owned(),
                listed: client.role,
                acting,
            });
        }

        Ok(&client.token)
    }
}

impl ClientEntry {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

impl Role {
    pub fn name(&self) -> &'static str {
        match self {
            Role::Seeker => "seeker",
            Role::Finder => "finder",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_gets_its_token_only_as_what_the_file_lists_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("clients.toml");
        fs::write(
            &path,
            "[[client]]\nid = \"john-doe\"\nrole = \"seeker\"\ntoken = \"john-doe-secret\"\n",
        )
        .unwrap();

        let clients = ClientsFile::read(&path).unwrap();

        assert_eq!(
            clients.token("john-doe", Role::Seeker).unwrap(),
            "john-doe-secret"
        );
        assert_eq!(
            clients.token("john-doe", Role::Finder).err().unwrap().to_string(),
            format!(
                "{} lists \"john-doe\" as a seeker, but it acts as a finder",
                path.display()
            )
        );
        assert_eq!(
            clients.token("jane-doe", Role::Finder).err().unwrap().to_string(),
            format!(
                "{} has no client \"jane-doe\": add it with role \"finder\", then restart the broker",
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
            "[[client]]\nid = \"john-doe\"\nrole = \"seeker\"\ntoken = \"big-secret-that-never-ends\n",
        )
        .unwrap();

        let error = ClientsFile::read(&path).err().unwrap();

        assert_eq!(
            error.to_string(),
            format!(
                "{} isn't a clients file: line 4: invalid basic string, expected `\"`",
                path.display()
            )
        );
    }
}
