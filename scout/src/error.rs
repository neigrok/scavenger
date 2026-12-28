use std::path::PathBuf;

use clients::clients_file::ClientsFileError;
use counterparty::placing::port::BrokerError;
use order_content::terms::ContentError;

use crate::domain::numbers::{Cursor, ItemNumber, OrderNumber, TellingNumber};
use crate::store::batches::CommitError;
use crate::store::database::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("scout isn't connected to a broker: there is no {}", .path.display())]
    NotConnected { path: PathBuf },
    #[error("{} isn't a connection: {reason}", .path.display())]
    BadConnection { path: PathBuf, reason: String },
    #[error("no token was given to connect with")]
    NoToken,
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error("{0}")]
    Broker(#[from] BrokerError),
    #[error("{order} was sent, but the broker's answer never came: {source}")]
    Unconfirmed {
        order: OrderNumber,
        source: BrokerError,
    },
    #[error("the broker refuses the order: {0}")]
    OrderRefused(BrokerError),
    #[error("that can't be an order: {0}")]
    Content(#[from] ContentError),
    #[error("that can't be an order: {0}")]
    Terms(String),
    #[error("there is no order {0}")]
    UnknownOrder(OrderNumber),
    #[error("there is no item {0}")]
    UnknownItem(ItemNumber),
    #[error("{cursor} is ahead of all scout has told: that ends at {}", .newest.value())]
    CursorAhead {
        cursor: Cursor,
        newest: TellingNumber,
    },
    #[error("{} can't be written: {reason}", .path.display())]
    Unwritable { path: PathBuf, reason: String },
    #[error("scout can't tell where it is: {0}")]
    Homeless(String),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("an HTTP client can't be made: {0}")]
    Http(#[from] reqwest::Error),
}

impl From<CommitError> for Error {
    fn from(error: CommitError) -> Self {
        match error {
            CommitError::Outdated => {
                unreachable!("an outdated commit is decided again, not told")
            }
            CommitError::Store(error) => Error::Store(error),
        }
    }
}

impl Error {
    // what whoever ran the command does about it
    pub fn next_step(&self) -> String {
        match self {
            Error::NotConnected { .. } | Error::BadConnection { .. } | Error::NoToken => {
                "run once on this computer: scout connect --clients <scavenger>/infra/clients.toml"
                    .to_owned()
            }
            Error::Clients(_) => {
                "check the path and that --client is an id listed in that file".to_owned()
            }
            Error::Broker(error) => Self::after_broker_error(error).to_owned(),
            Error::Unconfirmed { order, .. } => {
                format!(
                    "don't place it again: `scout new {order}` finds out whether the broker has it"
                )
            }
            Error::OrderRefused(error) if error.is_outage() => {
                Self::after_broker_error(error).to_owned()
            }
            Error::OrderRefused(_) | Error::Content(_) | Error::Terms(_) => {
                "change what it complains about and run the command again".to_owned()
            }
            Error::UnknownOrder(_) => "see the orders with `scout orders`".to_owned(),
            Error::UnknownItem(_) => "see the items with `scout list`".to_owned(),
            Error::CursorAhead { .. } => {
                "use the cursor at the end of the last `scout new`, as it was printed".to_owned()
            }
            Error::Unwritable { .. } | Error::Homeless(_) => {
                "give scout a folder it may write to: --home <folder>, or SCOUT_HOME".to_owned()
            }
            Error::Store(_) => {
                "run it again; if it fails the same way, look at scout.db in scout's .scout folder"
                    .to_owned()
            }
            Error::Http(_) => "run it again".to_owned(),
        }
    }

    fn after_broker_error(error: &BrokerError) -> &'static str {
        match error {
            BrokerError::Unreachable { .. } => {
                "start the broker (docker compose -f infra/compose.yaml up -d in scavenger), then run it again"
            }
            BrokerError::TokenRefused { .. } => {
                "the broker reads its clients at start: add this client to infra/clients.toml, restart the broker, \
                 then run `scout connect` again"
            }
            BrokerError::Refused { .. }
            | BrokerError::CursorUnknown { .. }
            | BrokerError::Unreadable { .. } => {
                "run it again; if it fails the same way, look at the broker's log"
            }
        }
    }
}
