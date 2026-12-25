use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde::Deserialize;

use crate::error::Error;
use crate::shoppers::{Shopper, Shoppers};

#[derive(Parser)]
#[command(about = "Lets several shoppers talk to the same people through one Telegram bot")]
pub struct Cli {
    #[arg(
        long,
        env = "COORDINATOR_CONFIG",
        default_value = "coordinator/coordinator.toml"
    )]
    pub config: PathBuf,
    #[arg(
        long,
        env = "COORDINATOR_DATABASE",
        default_value = "data/coordinator.db"
    )]
    pub database: PathBuf,
    #[arg(long, env = "COORDINATOR_LISTEN", default_value = "127.0.0.1:7703")]
    pub listen: SocketAddr,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    bot_token: String,
    #[serde(default)]
    shopper: Vec<ShopperIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopperIn {
    name: String,
    token: String,
}

pub struct Settings {
    file: ConfigFile,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let unreadable = |reason: String| Error::Config {
            path: path.to_path_buf(),
            reason,
        };
        let text = std::fs::read_to_string(path).map_err(|error| unreadable(error.to_string()))?;

        // the file holds tokens, so a line that doesn't read is named by its number alone
        let file = toml::from_str(&text).map_err(|error: toml::de::Error| {
            let start = error.span().map_or(0, |span| span.start);
            let line = text[..start].matches('\n').count() + 1;
            unreadable(format!("line {line} isn't as the example's"))
        })?;

        Ok(Self { file })
    }

    pub fn bot_token(&self) -> &str {
        &self.file.bot_token
    }

    pub fn shoppers(&self) -> Result<Shoppers, Error> {
        let shoppers = self.file.shopper.iter();

        Shoppers::new(shoppers.map(|one| Shopper::new(&one.name, &one.token)).collect())
    }
}
