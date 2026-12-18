use clients::clients_file::ClientsFileError;
use counterparty::taking::broker::BrokerError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the config at {path} can't be read: {reason}")]
    Config { path: String, reason: String },
    #[error("no {key} in {path}")]
    Missing { key: &'static str, path: String },
    #[error("the broker's address {broker} can't be read: {reason}")]
    BrokerUrl { broker: String, reason: String },
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error("the client the researcher places its orders with can't be made: {0}")]
    Placing(#[from] reqwest::Error),
    #[error("the counterparty can't listen for the signal to stop: {0}")]
    Signals(#[from] std::io::Error),
}
