use std::sync::Arc;

use broker::{Broker, ClientsFile, Config, StartupError, SystemClock};
use broker_api::WireEvents;
use broker_files::{LocalFiles, VolumeFreeSpace};
use broker_store::Database;
use clap::Parser;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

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

    let clients = ClientsFile::read(&config.clients)?;
    let database = Database::connect(
        &config.database_url,
        Arc::new(SystemClock),
        Arc::new(WireEvents),
    )
    .await?;
    let files = LocalFiles::new(
        config.files.clone(),
        config.free_disk_floor,
        Arc::new(VolumeFreeSpace),
    )
    .await
    .map_err(|source| StartupError::Files {
        folder: config.files.clone(),
        source,
    })?;

    Broker::new(Arc::new(database), Arc::new(files), clients).serve(config.listen).await
}
