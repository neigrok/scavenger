use std::net::SocketAddr;

use clients::clients_file::ClientsFileError;
use maintenance_actions::chat::ChatError;
use maintenance_actions::repositories::StoreError;
use telegram_bot::bot::BotError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the config at {path} can't be read: {reason}")]
    Config { path: String, reason: String },
    #[error("no {key} in {path}")]
    Missing { key: &'static str, path: String },
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
    #[error(transparent)]
    Bot(#[from] BotError),
    #[error("maintenance can't listen on {address}: {source}")]
    Listen {
        address: SocketAddr,
        source: std::io::Error,
    },
    #[error("maintenance can't listen for the signal to stop: {0}")]
    Signals(std::io::Error),
    #[error("maintenance stopped serving: {0}")]
    Serve(std::io::Error),
}
