use shopper_actions::errands::wake_errands::WakeErrands;

use crate::error::Error;
use crate::timing::Bell;

// tells errands that their time has come: to stop waiting for the slowest place, or for all of them
pub async fn wake(wake_errands: &WakeErrands<'_>, bell: &Bell<'_>) -> Result<(), Error> {
    let mut listener = bell.listener();

    while !bell.is_stopping() {
        listener.listen_anew();
        let next = wake_errands.run(bell.now()).await?;

        listener.ring_or(next).await;
    }

    Ok(())
}
