use std::time::Duration;

use shopper_actions::chat::Chat;
use shopper_actions::messages::hear::{Hear, HearError, Reaction};
use shopper_actions::repositories::MessageRepository;
use shopper_chat::telegram::TelegramInbox;
use shopper_domain::people::{People, Person};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::error::Error;

// how long the bot waits for something to come, and so the longest a stop waits for it
const LISTENING: Duration = Duration::from_secs(10);

// hears the shopper's chats until stopped: a person's words are kept and wake their turns
pub async fn listen(
    mut inbox: TelegramInbox,
    people: &People,
    messages: &dyn MessageRepository,
    chat: &dyn Chat,
    turns: &[(&Person, Notify)],
    stopping: &CancellationToken,
) -> Result<(), Error> {
    while !stopping.is_cancelled() {
        let heard = match inbox.listen(LISTENING).await {
            Ok(heard) => heard,
            Err(error) => {
                warn!(%error, "the bot can't hear its chats yet");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    _ = stopping.cancelled() => {}
                }
                continue;
            }
        };

        for heard in &heard {
            match Hear::new(people, messages, chat).run(heard).await {
                Ok(Reaction::Kept(writer)) => {
                    let woken = turns.iter().find(|(person, _)| person.telegram() == writer);
                    if let Some((_, wake)) = woken {
                        wake.notify_one();
                    }
                }
                Ok(Reaction::AskedForWords) => {
                    info!("a person wrote no words, and was asked for them")
                }
                Ok(Reaction::ToldTheirId) => {
                    info!("someone off the list wrote, and was told their id")
                }
                Ok(Reaction::LeftGroup) => info!("the bot left a group it was in"),
                Err(HearError::Chat(error)) => warn!(%error, "the bot passed over what it heard"),
                Err(HearError::Store(error)) => return Err(error.into()),
            }
        }
    }

    // a person's message is kept once whatever comes again, so a failed confirm repeats only lines to strangers
    if let Err(error) = inbox.confirm().await {
        warn!(%error, "the bot can't confirm what it heard, so the next start hears it again");
    }

    Ok(())
}
