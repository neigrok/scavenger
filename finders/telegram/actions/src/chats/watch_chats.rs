use telegram_domain::chat::Chat;

use crate::repositories::{ChatRepository, StoreError};
use crate::telegram::{Telegram, TelegramError};

#[derive(Debug, thiserror::Error)]
pub enum WatchChatsError {
    #[error(transparent)]
    Telegram(#[from] TelegramError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// joins every chat the finder is set to watch, keeping how far back each is mirrored
pub struct WatchChats<'a> {
    telegram: &'a dyn Telegram,
    chats: &'a dyn ChatRepository,
}

impl<'a> WatchChats<'a> {
    pub fn new(telegram: &'a dyn Telegram, chats: &'a dyn ChatRepository) -> Self {
        Self { telegram, chats }
    }

    pub async fn run(&self, usernames: &[String]) -> Result<Vec<Chat>, WatchChatsError> {
        let mut watched = Vec::new();

        for username in usernames {
            let joined = self.telegram.join(username).await?;
            let stored = self.chats.find(joined.id()).await?;

            let chat = match stored {
                Some(stored) => stored.with_names(joined.username(), joined.title()),
                None => joined,
            };

            self.chats.put(&chat).await?;
            watched.push(chat);
        }

        Ok(watched)
    }
}

#[cfg(test)]
mod tests {
    use telegram_domain::chat::{ChatId, History};

    use super::*;
    use crate::testing::{FakeChats, FakeTelegram};

    #[tokio::test]
    async fn a_chat_watched_again_keeps_its_mirrored_history() {
        let telegram = FakeTelegram::new();
        let chats = FakeChats::new();
        let walked =
            Chat::new(ChatId::new(1), "fleamarket", "Old title").with_history(History::Complete);

        telegram.chats.lock().await.push(Chat::new(ChatId::new(1), "fleamarket", "Flea market"));
        chats.put(&walked).await.unwrap();

        let watched =
            WatchChats::new(&telegram, &chats).run(&["@fleamarket".to_owned()]).await.unwrap();

        assert_eq!(
            watched,
            [Chat::new(ChatId::new(1), "fleamarket", "Flea market")
                .with_history(History::Complete)]
        );
    }
}
