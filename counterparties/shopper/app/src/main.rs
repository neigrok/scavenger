mod alarm;
mod answer;
mod config;
mod error;
mod follow;
mod listen;
mod paint;
mod serve;
mod timing;
mod wake;
mod work;

use clap::Parser;
use operator::Operator;
use operator::telegram::TelegramOperator;
use telegram_bot::bot::Bot;
use telegram_bot::ids::ChatId;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::{Cli, Settings};
use crate::error::Error;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config)?;
    let operator = settings.operator()?.map(|operator| {
        TelegramOperator::new(Bot::new(operator.token()), ChatId::new(operator.chat()))
    });

    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(log_filter)
        .finish()
        .init();

    // the operator hears of the shopper's troubles from the maintenance bot, as of the counterparties'
    let outcome = serve::run(
        &settings,
        operator.as_ref().map(|operator| operator as &dyn Operator),
    )
    .await;

    if let Err(error) = &outcome
        && let Some(operator) = &operator
    {
        let told = operator.tell(&format!("The shopper stopped: {error}")).await;

        if let Err(not_told) = told {
            tracing::warn!(error = %not_told, "the operator can't be told the shopper stopped");
        }
    }

    outcome
}
