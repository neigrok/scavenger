use clients::clients_file::ClientsFileError;
use shopper_actions::repositories::StoreError;
use shopper_domain::people::PeopleError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the config at {path} can't be read: {reason}")]
    Config { path: String, reason: String },
    #[error("no {key} in {path}")]
    Missing { key: &'static str, path: String },
    #[error("bot_token in {path} doesn't read as a bot's token, <bot id>:<secret>")]
    Token { path: String },
    #[error("bot_token in {path} is the maintenance bot's: the shopper needs a bot of its own")]
    SameBot { path: String },
    #[error("{given} without {missing} in {path}: the maintenance bot needs both, or neither")]
    Unpaired {
        given: &'static str,
        missing: &'static str,
        path: String,
    },
    #[error(
        "{error} in {path}: list each person once, as [[person]] with their name and telegram id"
    )]
    People { path: String, error: PeopleError },
    #[error("the broker's address {broker} doesn't read as a URL: {reason}")]
    BrokerUrl { broker: String, reason: String },
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error("the shopper can't make its broker client: {0}")]
    Broker(reqwest::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the shopper can't listen for the signals that stop it: {0}")]
    Signals(std::io::Error),
}
