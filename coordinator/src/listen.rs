use std::time::Duration;

use tracing::{error, warn};

use crate::error::Error;
use crate::shoppers::Shoppers;
use crate::store::Store;
use crate::telegram::Telegram;

const WAIT: Duration = Duration::from_secs(25);
const PAUSE: Duration = Duration::from_secs(5);

// takes what people write from Telegram and hands it out, for as long as the coordinator runs
pub async fn listen(telegram: &Telegram, store: &Store, shoppers: &Shoppers) {
    loop {
        match hand_out_new(telegram, store, shoppers).await {
            Ok(()) => continue,
            Err(error @ (Error::Unreachable(_) | Error::Telegram(_))) => {
                warn!(%error, "the coordinator can't hear Telegram, and tries again");
            }
            Err(error) => error!(%error, "what came from Telegram isn't handed out yet"),
        }

        tokio::time::sleep(PAUSE).await;
    }
}

async fn hand_out_new(
    telegram: &Telegram,
    store: &Store,
    shoppers: &Shoppers,
) -> Result<(), Error> {
    let taken = store.taken().await?;

    for update in telegram.updates_after(taken, WAIT).await? {
        store.hand_out(&update, shoppers).await?;
    }

    Ok(())
}
