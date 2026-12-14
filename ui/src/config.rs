use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use clients::clients_file::{ClientsFile, Role};
use reqwest::Url;
use seeker::http_broker::Token;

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

impl Config {
    pub fn read_token(&self) -> Result<Token, StartupError> {
        let listed = ClientsFile::read(&self.clients)?;
        let token = listed.token(&self.client, Role::Seeker)?;

        Ok(Token::new(token.to_owned()))
    }
}
