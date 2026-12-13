use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::Parser;
use clients::clients_file::{ClientsFile, Role};
use reqwest::Url;

use crate::broker::ids::ClientId;
use crate::startup_error::StartupError;

#[derive(Parser)]
#[command(about = "A seeker console for scavenger's order broker")]
pub struct Config {
    #[arg(long, env = "UI_LISTEN", default_value = "127.0.0.1:7701")]
    pub listen: SocketAddr,

    #[arg(
        long,
        env = "UI_ORIGINS",
        value_delimiter = ',',
        default_value = "http://127.0.0.1:7701,http://localhost:7701"
    )]
    pub origins: Vec<Url>,

    #[arg(long, env = "BROKER_URL", default_value = "http://127.0.0.1:7700")]
    pub broker: Url,

    #[arg(long, env = "BROKER_CLIENTS", default_value = "infra/clients.toml")]
    pub clients: PathBuf,

    #[arg(long, env = "UI_CLIENT", default_value = "ui-seeker")]
    pub client: String,
}

pub struct Token(String);

impl Token {
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    pub fn read(clients: &Path, client: &ClientId) -> Result<Token, StartupError> {
        let listed = ClientsFile::read(clients)?;
        let token = listed.token(client.as_str(), Role::Seeker)?;

        Ok(Token::new(token.to_owned()))
    }

    pub fn secret(&self) -> &str {
        &self.0
    }
}
