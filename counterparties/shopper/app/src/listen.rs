use std::time::Duration;

use shopper_actions::chat::Chat;
use shopper_actions::errands::press_button::{PressButtonError, Pressed};
use shopper_actions::messages::hear::{Hear, HearError, Hearing};
use shopper_chat::telegram::TelegramInbox;
use shopper_domain::answer::Reaction;
use tracing::{info, warn};

use crate::error::Error;
use crate::people::Turns;
use crate::timing::Bell;

// how long the bot waits for something to come, and so the longest a stop waits for it
const LISTENING: Duration = Duration::from_secs(10);
// how long a bot that can't hear is left before it is tried again
const RETRYING: Duration = Duration::from_secs(5);

// hears the shopper's chats until stopped: a person's words are kept and wake their turns, and a press is taken at once
pub async fn listen(
    mut inbox: TelegramInbox,
    hear: &Hear<'_>,
    chat: &dyn Chat,
    turns: &Turns,
    bell: &Bell<'_>,
) -> Result<(), Error> {
    while !bell.is_stopping() {
        let heard = match inbox.listen(LISTENING).await {
            Ok(heard) => heard,
            Err(error) => {
                warn!(%error, "the bot can't hear its chats yet");
                bell.pause(RETRYING).await;
                continue;
            }
        };

        for heard in &heard {
            match hear.run(heard, bell.now()).await {
                Ok(Hearing::Kept(message)) => {
                    turns.wake(message.person());

                    // seen at once, while the turn is only beginning
                    if let Err(error) = chat.react(message, Reaction::Seen).await {
                        warn!(%error, "a person's message can't be marked as read");
                    }
                }
                Ok(Hearing::AskedForWords) => {
                    info!("a person wrote no words, and was asked for them")
                }
                Ok(Hearing::Pressed(Pressed::Stopped(errand))) => {
                    info!(%errand, "a person stopped an errand")
                }
                Ok(Hearing::Pressed(Pressed::TooLate(errand))) => {
                    info!(%errand, "a person stopped an errand that had ended")
                }
                Ok(Hearing::Pressed(Pressed::Marked(errand, mark))) => {
                    info!(%errand, ?mark, "a person marked what an errand found")
                }
                Ok(Hearing::Pressed(Pressed::Watched(errand))) => {
                    info!(%errand, "a person had an errand watched")
                }
                Ok(Hearing::Pressed(Pressed::AlreadyWatched(errand))) => {
                    info!(%errand, "a person had an errand watched that was watched already")
                }
                Ok(Hearing::Pressed(Pressed::Unwatchable(errand))) => {
                    info!(%errand, "a person asked to watch an errand that has nothing to watch for")
                }
                Ok(Hearing::Pressed(Pressed::Unwatched(errand))) => {
                    info!(%errand, "a person stopped watching an errand")
                }
                Ok(Hearing::Pressed(Pressed::Unknown)) => {
                    warn!("a person pressed a button of a message that isn't kept")
                }
                Ok(Hearing::AskedOwner) => {
                    info!("someone off the list wrote, and the owner was asked to let them in")
                }
                Ok(Hearing::OwnerUnreachable(error)) => {
                    warn!(%error, "someone off the list wrote, and the owner can't be asked yet")
                }
                Ok(Hearing::PassedOver) => {
                    info!("someone the owner turned away wrote, and was passed over")
                }
                Ok(Hearing::LeftGroup) => info!("the bot left a group it was in"),
                Err(HearError::Chat(error) | HearError::Press(PressButtonError::Chat(error))) => {
                    warn!(%error, "the bot couldn't answer what it heard")
                }
                Err(HearError::Store(error) | HearError::Press(PressButtonError::Store(error))) => {
                    return Err(error.into());
                }
            }
        }
    }

    // a person's message is kept once and a press does again what it did, whatever comes again, so a failed confirm
    // repeats only lines to strangers
    if let Err(error) = inbox.confirm().await {
        warn!(%error, "the bot can't confirm what it heard, so the next start hears it again");
    }

    Ok(())
}
