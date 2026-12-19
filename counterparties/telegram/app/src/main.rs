mod config;
mod error;
mod mirror;
mod search;
mod serve;

use clap::Parser;
use operator::Operator;
use operator::maintenance::MaintenanceOperator;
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

    // the operator hears of a failure through maintenance, as of everything else
    if let Err(error) = &outcome
        && let Ok(token) = settings.broker_token()
        && let Ok(operator) = MaintenanceOperator::new(&settings.maintenance(), &token)
    {
        let told = operator
            .tell(&format!(
                "The Telegram counterparty's {} stopped: {error}",
                command.name()
            ))
            .await;

        if let Err(not_told) = told {
            tracing::warn!(error = %not_told, "the operator can't be told the Telegram counterparty stopped");
        }
    }

    outcome
}
