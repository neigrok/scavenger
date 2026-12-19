use std::sync::Arc;
use std::time::Duration;

use maintenance_actions::chat::{Heard, OperatorChat};
use maintenance_actions::hearing::hear_press::{HearPress, PressHeard};
use maintenance_actions::hearing::hear_words::{HearWords, WordsHeard};
use maintenance_api::router::Stores;
use maintenance_chat::telegram::TelegramInbox;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

// what the operator writes and presses, heard as it comes and taken to the questions and commands it is for
pub struct Listen {
    stores: Stores,
    chat: Arc<dyn OperatorChat>,
}

impl Listen {
    const WAIT: Duration = Duration::from_secs(30);
    // Telegram unreachable, the inbox asks again after this
    const PAUSE: Duration = Duration::from_secs(5);

    pub fn new(stores: Stores, chat: Arc<dyn OperatorChat>) -> Self {
        Self { stores, chat }
    }

    pub async fn run(self, mut inbox: TelegramInbox, shutdown: CancellationToken) {
        loop {
            let heard = tokio::select! {
                _ = shutdown.cancelled() => break,
                heard = inbox.heard(Self::WAIT) => heard,
            };

            let heard = match heard {
                Ok(heard) => heard,
                Err(error) => {
                    warn!(%error, "the operator's chat can't be heard; asking again shortly");
                    tokio::select! {
                        _ = shutdown.cancelled() => break,
                        _ = tokio::time::sleep(Self::PAUSE) => continue,
                    }
                }
            };

            for each in heard {
                self.take(each).await;
            }
        }

        // what was taken is confirmed, so the next start doesn't hear it again
        if let Err(error) = inbox.confirm().await {
            warn!(%error, "what the operator said last wasn't confirmed; it will be heard again");
        }
    }

    pub async fn take(&self, heard: Heard) {
        let stores = &self.stores;

        match heard {
            Heard::Wrote(wrote) => {
                let hear = HearWords::new(
                    &*stores.questions,
                    &*stores.commands,
                    &*stores.batches,
                    &*self.chat,
                );

                match hear.run(&wrote).await {
                    Ok(WordsHeard::Answered { asker }) => {
                        info!(%asker, "the operator answered a question")
                    }
                    Ok(WordsHeard::Commanded { client }) => {
                        info!(%client, "the operator gave a command")
                    }
                    Ok(WordsHeard::Helped | WordsHeard::Unplaced) => {}
                    Err(error) => warn!(%error, "what the operator wrote wasn't taken"),
                }
            }
            Heard::Pressed { press, choice } => {
                let hear = HearPress::new(&*stores.questions, &*stores.batches, &*self.chat);

                match hear.run(&press, choice).await {
                    Ok(PressHeard::Answered { asker }) => {
                        info!(%asker, "the operator answered a question")
                    }
                    Ok(PressHeard::Refused | PressHeard::Unknown) => {}
                    Err(error) => warn!(%error, "what the operator pressed wasn't taken"),
                }
            }
        }
    }
}
