mod config;
mod error;
mod mirror;
mod search;
mod serve;

use clap::Parser;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::{Cli, Command, Settings};
use crate::error::Error;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config)?;
    let command = cli.command.unwrap_or(Command::Watch);

    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(log_filter)
        .finish()
        .init();

    let outcome = match &command {
        Command::Watch => serve::run(&settings).await,
        Command::Search { words, limit } => search::run(&settings, words, *limit).await,
    };

    // logged as every line is, so maintenance's watch tells the operator of it with the rest
    if let Err(error) = &outcome {
        tracing::error!(command = command.name(), %error, "the Telegram counterparty stopped");
    }

    outcome
}
