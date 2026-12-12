use std::sync::Arc;

use clap::Parser;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;
use ui::{Config, Connection, HttpBroker, StartupError, Token, Ui};

#[tokio::main]
async fn main() -> Result<(), StartupError> {
    let config = Config::parse();

    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env()?;
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_span_list(false)
        .with_env_filter(log_filter)
        .finish()
        .try_init()?;

    let token = Token::read(&config.clients, &config.client)?;
    let connection = Connection::new(config.broker, config.client);
    let broker = HttpBroker::new(connection.clone(), token)?;

    Ui::new(connection, Arc::new(broker)).serve(config.listen).await
}
