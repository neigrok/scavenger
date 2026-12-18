use std::time::Duration;

use operator::Operator;
use shopper_actions::log::follow_log::{FollowLog, FollowLogError, Followed};
use tracing::{debug, warn};

use crate::alarm::Alarm;
use crate::error::Error;
use crate::timing::Bell;

// how long a broker that can't be read is left before it is tried again: someone is waiting
const RETRYING: Duration = Duration::from_secs(5);

// follows the broker's log, each read waiting there for news, and tells each errand what happened to its orders
pub async fn follow(
    follow_log: &FollowLog<'_>,
    bell: &Bell<'_>,
    operator: Option<&dyn Operator>,
) -> Result<(), Error> {
    let alarm = Alarm::new(operator);

    loop {
        // a read cut off by a stop is read again at the next start, which changes nothing it had told
        let followed = tokio::select! {
            followed = follow_log.run(bell.now()) => followed,
            _ = bell.stopped() => return Ok(()),
        };

        match followed {
            Ok(Followed::Read { facts }) => {
                debug!(facts, "the broker's log was read");
                alarm.clear();
            }
            Ok(Followed::AnotherLog) => {
                warn!(
                    "the broker has a new database, and the orders under way are gone with the old one"
                );
            }
            Err(FollowLogError::Store(error)) => return Err(error.into()),
            Err(FollowLogError::Broker(error)) => {
                warn!(%error, "the broker's log can't be read yet");
                let trouble = format!(
                    "The shopper can't read what the counterparties find, and keeps trying: {error}"
                );
                alarm.raise(&trouble).await;
                bell.pause(RETRYING).await;
            }
        }
    }
}
