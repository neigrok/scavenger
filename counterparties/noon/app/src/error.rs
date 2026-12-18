use clients::clients_file::ClientsFileError;
use counterparty::taking::broker::BrokerError;
use noon_store::StoreError;
use tracing_subscriber::filter::ParseError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the config at {path} can't be read: {reason}")]
    Config { path: String, reason: String },
    #[error("no {key} in {path}")]
    Missing { key: &'static str, path: String },
    #[error("`{name}` isn't a browser profile: noon is read as one of {known}")]
    Profile { name: String, known: String },
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Site(#[from] noon_site::Error),
    #[error("the log's filter can't be read: {0}")]
    LogFilter(#[from] ParseError),
    #[error("the counterparty can't listen for the signal to stop: {0}")]
    Signals(#[from] std::io::Error),
}
