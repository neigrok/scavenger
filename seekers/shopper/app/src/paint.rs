use std::time::Duration;

use shopper_actions::chat::ChatError;
use shopper_actions::errands::paint_errands::{Drawn, PaintErrands, PaintErrandsError};
use shopper_domain::people::Person;
use tracing::warn;

use crate::error::Error;
use crate::timing::Bell;

// Telegram takes about one message a second to a chat, and a drawing itself takes most of another
const PACE: Duration = Duration::from_secs(1);
// how long a chat that can't be drawn in is left before it is tried again
const RETRYING: Duration = Duration::from_secs(10);

// keeps a person's live messages showing how their errands go, one drawing at a time
pub async fn paint(
    person: &Person,
    paint_errands: &PaintErrands<'_>,
    bell: &Bell<'_>,
) -> Result<(), Error> {
    let mut drawn = Drawn::new();
    let mut listener = bell.listener();

    while !bell.is_stopping() {
        listener.listen_anew();

        match paint_errands.run(person.telegram(), &mut drawn).await {
            Ok(true) => bell.pause(PACE).await,
            Ok(false) => listener.ring_or(None).await,
            Err(PaintErrandsError::Chat(ChatError::Flooded { wait, .. })) => {
                warn!(
                    person = person.name(),
                    wait = wait.as_secs(),
                    "a chat is drawn in too often"
                );
                bell.pause(wait).await;
            }
            Err(PaintErrandsError::Chat(
                error @ (ChatError::Unavailable { .. } | ChatError::Refused { .. }),
            )) => {
                warn!(person = person.name(), %error, "a live message waits to be drawn");
                bell.pause(RETRYING).await;
            }
            Err(PaintErrandsError::Store(error)) => return Err(error.into()),
        }
    }

    Ok(())
}
