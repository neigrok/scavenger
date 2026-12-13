use telegram_domain::post::{Change, Post, PostId};
use time::OffsetDateTime;

use crate::repositories::{ChatRepository, PostRepository, StoreError};

// mirrors what Telegram tells the account as it happens in a watched chat; other chats are passed over
pub struct TakeChange<'a> {
    posts: &'a dyn PostRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> TakeChange<'a> {
    pub fn new(posts: &'a dyn PostRepository, chats: &'a dyn ChatRepository) -> Self {
        Self { posts, chats }
    }

    pub async fn run(
        &self,
        change: Change,
        now: OffsetDateTime,
    ) -> Result<Vec<PostId>, StoreError> {
        let changed = match change {
            Change::Posted(post) | Change::Edited(post) => vec![post],
            Change::Deleted { chat, numbers } => {
                let deleted = self.posts.find_all(chat, &numbers).await?;

                deleted.into_iter().map(|post| post.with_deleted_at(now)).collect::<Vec<Post>>()
            }
        };

        let Some(first) = changed.first() else {
            return Ok(Vec::new());
        };

        if self.chats.find(first.id().chat()).await?.is_none() {
            return Ok(Vec::new());
        }

        self.posts.put_all(&changed).await?;

        Ok(changed.iter().map(|post| post.id()).collect())
    }
}

#[cfg(test)]
mod tests {
    use telegram_domain::chat::{Chat, ChatId};
    use telegram_domain::post::PostNumber;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeChats, FakePosts, post};

    #[tokio::test]
    async fn a_deleted_post_stays_mirrored_as_deleted() {
        let posts = FakePosts::new();
        let chats = FakeChats::new();
        let now = datetime!(2026-12-13 12:00 UTC);

        chats.put(&Chat::new(ChatId::new(1), "fleamarket", "Flea market")).await.unwrap();
        posts.put_all(&[post(1, 20)]).await.unwrap();

        let deletion = Change::Deleted {
            chat: ChatId::new(1),
            numbers: vec![PostNumber::new(20), PostNumber::new(21)],
        };

        let changed = TakeChange::new(&posts, &chats).run(deletion, now).await.unwrap();

        let deleted = posts.find(post(1, 20).id()).await.unwrap().unwrap();

        assert_eq!(changed, [post(1, 20).id()]);
        assert_eq!(deleted.deleted_at(), Some(now));
    }

    #[tokio::test]
    async fn a_post_in_a_chat_nobody_watches_is_passed_over() {
        let posts = FakePosts::new();
        let chats = FakeChats::new();

        let changed = TakeChange::new(&posts, &chats)
            .run(Change::Posted(post(2, 20)), datetime!(2026-12-13 12:00 UTC))
            .await
            .unwrap();

        assert!(changed.is_empty());
        assert_eq!(posts.count(ChatId::new(2)).await.unwrap(), 0);
    }
}
