use std::collections::HashMap;

use serde::Deserialize;

use crate::errors::ContractError;

#[derive(Deserialize)]
struct ClientsFile {
    client: Vec<ClientEntry>,
}

#[derive(Deserialize)]
struct ClientEntry {
    id: String,
    token: String,
}

pub struct Clients {
    path: String,
    tokens: HashMap<String, String>,
}

impl Clients {
    pub fn read(path: &str) -> Result<Clients, ContractError> {
        let unreadable = |reason: String| ContractError::Clients {
            path: path.to_string(),
            reason,
        };

        let text = std::fs::read_to_string(path)
            .map_err(|error| unreadable(format!("can't be read: {error}")))?;
        let file: ClientsFile =
            toml::from_str(&text).map_err(|error| unreadable(format!("isn't TOML: {error}")))?;
        let tokens = file.client.into_iter().map(|client| (client.id, client.token)).collect();

        Ok(Clients {
            path: path.to_string(),
            tokens,
        })
    }

    pub fn token(&self, id: &str) -> Result<&str, ContractError> {
        let Some(token) = self.tokens.get(id) else {
            return Err(ContractError::Clients {
                path: self.path.clone(),
                reason: format!("has no client {id}; the contract run plays it"),
            });
        };

        Ok(token)
    }
}
