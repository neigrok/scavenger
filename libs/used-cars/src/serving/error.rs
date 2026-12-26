use crate::store::StoreError;
use clients::clients_file::ClientsFileError;
use counterparty::taking::broker::BrokerError;
use used_cars_actions::site::SiteError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the config at {path} can't be read: {reason}")]
    Config { path: String, reason: String },
    #[error("no {key} in {path}")]
    Missing { key: &'static str, path: String },
    #[error("the sample can't be kept in {path}: {reason}")]
    Sample { path: String, reason: String },
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Site(#[from] SiteError),
    #[error("the counterparty can't listen for the signal to stop: {0}")]
    Signals(#[from] std::io::Error),
}
