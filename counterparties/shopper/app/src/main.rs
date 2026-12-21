mod alarm;
mod answer;
mod config;
mod error;
#[allow(dead_code)]
mod follow;
mod listen;
mod owner;
#[allow(dead_code)]
mod paint;
mod people;
mod serve;
mod tasks;
mod timing;
#[allow(dead_code)]
mod wake;
#[allow(dead_code)]
mod work;

use clap::Parser;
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

    let outcome = serve::run(&settings, &operator).await;

    // logged as every line is, so maintenance's watch tells the operator of it with the rest
    if let Err(error) = &outcome {
        tracing::error!(%error, "the shopper stopped");
    }

    outcome
}
