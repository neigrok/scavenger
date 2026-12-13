use carswitch_actions::deliveries::DeliverError;
use carswitch_actions::orders::AnswerOrderError;
use carswitch_actions::site::SiteError;
use carswitch_store::StoreError;
use clients::clients_file::ClientsFileError;
use finder::broker::BrokerError;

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
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Site(#[from] SiteError),
    #[error(transparent)]
    Answer(#[from] AnswerOrderError),
    #[error(transparent)]
    Deliver(#[from] DeliverError),
}
