use std::sync::Arc;

use clap::Parser;
use counterparty::placing::http_broker::HttpBroker;
use counterparty::placing::ids::ClientId;
use counterparty::placing::port::Connection;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;
use ui::{Config, FollowedLog, RandomIds, StartupError, SystemClock, Ui, UiOrigins};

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

    let token = config.read_token()?;
    let client = ClientId::new(config.client);
    let broker = HttpBroker::new(Connection::new(config.broker, client), token)?;

    let origins = UiOrigins::new(config.origins)?;
    let log = FollowedLog::new(1000);

    Ui::new(
        Arc::new(broker),
        Arc::new(log),
        Arc::new(SystemClock),
        Arc::new(RandomIds),
        Arc::new(origins),
        CancellationToken::new(),
    )
    .serve(config.listen)
    .await
}
