use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::watch;

use crate::placing::port::BrokerError as PlacingError;
use crate::taking::broker::BrokerError;
use crate::taking::courier::Courier;
use crate::taking::open_orders::OpenOrder;

// what a look missed that is worth another try soon
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct LookError {
    reason: String,
}

impl LookError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

impl From<BrokerError> for LookError {
    fn from(error: BrokerError) -> Self {
        LookError::new(&error.to_string())
    }
}

// a counterparty that places orders of its own while it looks, as for the order it looks for
impl From<PlacingError> for LookError {
    fn from(error: PlacingError) -> Self {
        LookError::new(&error.to_string())
    }
}

// when an order looked for is worth looking for again
#[derive(Clone, Debug)]
pub enum Again {
    After(Duration),
    // the look isn't through yet, as research between its rounds: it goes on after this, and only a look that is through
    // tells the owner it looked
    Underway(Duration),
    // once what the counterparty keeps of its place has changed. Listened to before it is read, so that no change is missed
    OnNews(watch::Receiver<()>),
    Never,
}

// what a counterparty does for an order it answered yes: looks through all its place has for it now, and gives the courier
// each thing as it is found. What it has to remember of the order until the next look, it keeps in `seen`
#[async_trait]
pub trait Look<Q, S>: Send + Sync {
    // an error says the look missed something; what it did find is delivered all the same
    async fn look(
        &self,
        order: &OpenOrder<Q>,
        seen: &mut S,
        courier: &Courier<'_>,
    ) -> Result<Again, LookError>;
}
