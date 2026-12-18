use telegram_domain::chat::Chat;
use telegram_domain::post::{Gap, PostId};

use crate::repositories::{ChatRepository, PostRepository, StoreError};
use crate::telegram::{Telegram, TelegramError};

#[derive(Debug, thiserror::Error)]
pub enum CatchUpError {
    #[error(transparent)]
    Telegram(#[from] TelegramError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaughtUp {
    chat: Chat,
    posts: Vec<PostId>,
}

impl CaughtUp {
    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    pub fn posts(&self) -> &[PostId] {
        &self.posts
    }
}

// mirrors what a chat posted since it was last caught up: what the live updates missed while away
pub struct CatchUp<'a> {
    telegram: &'a dyn Telegram,
    posts: &'a dyn PostRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> CatchUp<'a> {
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

    pub async fn run(&self, chat: &Chat) -> Result<CaughtUp, CatchUpError> {
        // a chat never caught up is caught up to what is mirrored of it, if anything
        let floor = match chat.caught_up() {
            Some(caught_up) => Some(caught_up),
            None => self.posts.newest(chat.id()).await?,
        };

        let gap = Gap::new(floor);
        let mut before = None;
        let mut newest = None;
        let mut caught = Vec::new();

        loop {
            let page = self.telegram.page(chat, before).await?;

            newest = newest.or(page.first().map(|post| post.id().number()));

            let filled = gap.fill(page);

            self.posts.put_all(filled.posts()).await?;
            caught.extend(filled.posts().iter().map(|post| post.id()));

            if filled.closed() {
                break;
            }

            before = filled.posts().last().map(|post| post.id().number());
        }

        let Some(newest) = newest else {
            return Ok(CaughtUp {
                chat: chat.clone(),
                posts: caught,
            });
        };

        let caught_up = chat.clone().with_caught_up(newest);
        self.chats.put(&caught_up).await?;

        Ok(CaughtUp {
            chat: caught_up,
            posts: caught,
        })
    }
}

#[cfg(test)]
mod tests {
    use telegram_domain::chat::ChatId;
    use telegram_domain::post::PostNumber;

    use super::*;
    use crate::testing::{FakeChats, FakePosts, FakeTelegram, post};

    #[tokio::test]
    async fn catching_up_fills_the_gap_below_a_live_post() {
        let chat = Chat::new(ChatId::new(1), "fleamarket", "Flea market")
            .with_caught_up(PostNumber::new(100));
        let telegram = FakeTelegram::new();
        let posts = FakePosts::new();
        let chats = FakeChats::new();

        posts.put_all(&[post(1, 100), post(1, 250)]).await.unwrap();
        *telegram.posts.lock().await = (1..=250).map(|number| post(1, number)).collect();

        let caught = CatchUp::new(&telegram, &posts, &chats).run(&chat).await.unwrap();

        let numbers = caught.posts().iter().map(|id| id.number().value()).collect::<Vec<_>>();

        assert_eq!(numbers.len(), 150);
        assert_eq!(numbers.first(), Some(&250));
        assert_eq!(numbers.last(), Some(&101));
        assert_eq!(posts.count(ChatId::new(1)).await.unwrap(), 151);
        assert_eq!(caught.chat().caught_up(), Some(PostNumber::new(250)));
        assert_eq!(
            chats.find(chat.id()).await.unwrap(),
            Some(caught.chat().clone())
        );
    }
}
