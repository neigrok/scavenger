mod alarm;
mod answer;
mod config;
mod error;
mod follow;
mod listen;
mod owner;
mod paint;
mod people;
mod serve;
mod timing;
mod wake;
mod work;

use clap::Parser;
use operator::Operator;
use operator::maintenance::MaintenanceOperator;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::{Cli, Settings};
use crate::error::Error;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config)?;
    let token = settings.broker_token()?;
    let operator = MaintenanceOperator::new(&settings.maintenance(), &token)?;

    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(log_filter)
        .finish()
        .init();

    // the operator hears of the shopper's troubles through maintenance, as of the counterparties'
    let outcome = serve::run(&settings, &operator).await;

    if let Err(error) = &outcome
        && let Err(not_told) = operator.tell(&format!("The shopper stopped: {error}")).await
    {
        tracing::warn!(error = %not_told, "the operator can't be told the shopper stopped");
    }

    outcome
}
