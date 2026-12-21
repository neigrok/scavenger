use clients::clients_file::ClientsFileError;
use operator::OperatorError;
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
    #[error("the operator can't be reached: {0}")]
    Operator(#[from] OperatorError),
    #[error("the shopper can't listen for the signals that stop it: {0}")]
    Signals(std::io::Error),
    #[error("the shopper's skills can't be read: {0}")]
    Skills(String),
}
