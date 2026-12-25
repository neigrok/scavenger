use std::sync::Arc;

use clap::Parser;
use coordinator::api::{Coordinator, router};
use coordinator::config::{Cli, Settings};
use coordinator::error::Error;
use coordinator::listen::listen;
use coordinator::store::Store;
use coordinator::telegram::Telegram;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing::info;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

const TELEGRAM: &str = "https://api.telegram.org";

#[tokio::main]
async fn main() -> Result<(), Error> {
    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt().json().flatten_event(true).with_env_filter(log_filter).init();

    let cli = Cli::parse();
    let settings = Settings::read(&cli.config)?;
    let coordinator = Arc::new(Coordinator {
        shoppers: settings.shoppers()?,
        store: Store::open(&cli.database).await?,
        telegram: Telegram::new(TELEGRAM, settings.bot_token()),
    });

    let listener = TcpListener::bind(cli.listen).await?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    info!(listen = %cli.listen, "the coordinator listens");

    // what is under way when it stops comes again: an update counts as taken only once it is handed out
    let serving = axum::serve(listener, router(Arc::clone(&coordinator)));
    tokio::select! {
        served = async { serving.await } => served?,
        () = listen(&coordinator.telegram, &coordinator.store, &coordinator.shoppers) => {}
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
    }

    Ok(())
}
