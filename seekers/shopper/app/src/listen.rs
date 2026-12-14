use std::time::Duration;

use shopper_actions::messages::answer::{Answer, AnswerError};
use shopper_actions::messages::hear::{Hear, HearError, Reaction};
use shopper_chat::telegram::{TelegramChat, TelegramInbox};
use shopper_store::Database;
use telegram_bot::bot::Bot;
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::config::Settings;
use crate::error::Error;

// how long the bot waits for something to come, and so the longest a stop waits for it
const LISTENING: Duration = Duration::from_secs(10);

// reads the shopper's chats for good; a failing store stops it, and the next start takes the batch again
pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before the bot listens, so a missing one fails before anyone is answered
    let people = settings.people()?;
    let token = settings.bot_token()?;
    let account = settings.bot_account()?;

    let database = Database::open(&settings.database(), account).await?;
    let messages = database.messages();
    let mut inbox = TelegramInbox::new(Bot::new(&token));
    let chat = TelegramChat::new(Bot::new(&token));

    // a stop is taken between batches, never in the middle of one or of a listen
    let stopping = CancellationToken::new();
    let mut interrupt = signal(SignalKind::interrupt()).map_err(Error::Signals)?;
    let mut terminate = signal(SignalKind::terminate()).map_err(Error::Signals)?;
    let stop = stopping.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        stop.cancel();
    });
    info!(people = people.all().len(), "the shopper listens");

    while !stopping.is_cancelled() {
        // whoever waits is answered before the bot listens again, those kept before a stop too
        for person in people.all() {
            match Answer::new(&messages, &chat).run(person).await {
                Ok(answered) if answered.is_empty() => {}
                Ok(answered) => info!(
                    person = person.name(),
                    messages = answered.len(),
                    "answered"
                ),
                Err(AnswerError::Chat(error)) => {
                    warn!(person = person.name(), %error, "a person's answer waits for the next try");
                }
                Err(AnswerError::Store(error)) => return Err(error.into()),
            }
        }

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
            match Hear::new(&people, &messages, &chat).run(heard).await {
                Ok(Reaction::Kept) => {}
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
    info!("the shopper stopped");

    Ok(())
}
