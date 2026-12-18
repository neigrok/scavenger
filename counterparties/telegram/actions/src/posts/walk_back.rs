use telegram_domain::chat::{Chat, History};
use telegram_domain::post::PostId;

use crate::repositories::{ChatRepository, PostRepository, StoreError};
use crate::telegram::{Telegram, TelegramError};

#[derive(Debug, thiserror::Error)]
pub enum WalkBackError {
    #[error(transparent)]
    Telegram(#[from] TelegramError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Walked {
    Page(Vec<PostId>),
    // the chat's first post is mirrored: nothing is older
    Complete(Chat),
}

// mirrors one page of a chat's past, older than its oldest mirrored post
pub struct WalkBack<'a> {
    telegram: &'a dyn Telegram,
    posts: &'a dyn PostRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> WalkBack<'a> {
    pub fn new(
        telegram: &'a dyn Telegram,
        posts: &'a dyn PostRepository,
        chats: &'a dyn ChatRepository,
    ) -> Self {
        Self {
            telegram,
            posts,
            chats,
        }
    }

    pub async fn run(&self, chat: &Chat) -> Result<Walked, WalkBackError> {
        match chat.history() {
            History::Complete => return Ok(Walked::Complete(chat.clone())),
            History::Walking => {}
        }

        let oldest = self.posts.oldest(chat.id()).await?;
        let page = self.telegram.page(chat, oldest).await?;

        if page.is_empty() {
            let complete = chat.clone().with_history(History::Complete);
            self.chats.put(&complete).await?;

            return Ok(Walked::Complete(complete));
        }

        self.posts.put_all(&page).await?;

        Ok(Walked::Page(page.iter().map(|post| post.id()).collect()))
    }
}

#[cfg(test)]
mod tests {
    use telegram_domain::chat::ChatId;

    use super::*;
    use crate::testing::{FakeChats, FakePosts, FakeTelegram, post};

    #[tokio::test]
    async fn the_walk_back_ends_at_the_chat_s_first_post() {
        let chat = Chat::new(ChatId::new(1), "fleamarket", "Flea market");
        let telegram = FakeTelegram::new();
        let posts = FakePosts::new();
        let chats = FakeChats::new();

        *telegram.posts.lock().await = (1..=150).map(|number| post(1, number)).collect();
        posts.put_all(&[post(1, 150)]).await.unwrap();

        let action = WalkBack::new(&telegram, &posts, &chats);

        let first = action.run(&chat).await.unwrap();
        let second = action.run(&chat).await.unwrap();
        let last = action.run(&chat).await.unwrap();

        assert!(matches!(first, Walked::Page(ids) if ids.len() == 100));
        assert!(matches!(second, Walked::Page(ids) if ids.len() == 49));
        let complete = chat.clone().with_history(History::Complete);

        assert_eq!(last, Walked::Complete(complete.clone()));
        assert_eq!(chats.find(chat.id()).await.unwrap(), Some(complete));
    }
}
