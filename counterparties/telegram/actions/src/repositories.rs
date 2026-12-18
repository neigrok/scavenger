use async_trait::async_trait;
use counterparty::taking::answers::AnswersError;
use counterparty::taking::judge::JudgeError;
use counterparty::taking::look::LookError;
use telegram_domain::ad::Ad;
use telegram_domain::chat::{Chat, ChatId};
use telegram_domain::post::{AlbumId, Post, PostId, PostNumber};
use time::OffsetDateTime;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the store can't {doing}: {reason}")]
pub struct StoreError {
    doing: String,
    reason: String,
}

impl StoreError {
    pub fn new(doing: &str, reason: &str) -> Self {
        Self {
            doing: doing.to_owned(),
            reason: reason.to_owned(),
        }
    }
}

impl From<StoreError> for AnswersError {
    fn from(error: StoreError) -> Self {
        AnswersError::new(&error.to_string())
    }
}

impl From<StoreError> for JudgeError {
    fn from(error: StoreError) -> Self {
        JudgeError::new(&error.to_string())
    }
}

impl From<StoreError> for LookError {
    fn from(error: StoreError) -> Self {
        LookError::new(&error.to_string())
    }
}

#[async_trait]
pub trait ChatRepository: Send + Sync {
    async fn put(&self, chat: &Chat) -> Result<(), StoreError>;

    async fn find(&self, id: ChatId) -> Result<Option<Chat>, StoreError>;

    async fn all(&self) -> Result<Vec<Chat>, StoreError>;
}

#[async_trait]
pub trait PostRepository: Send + Sync {
    // a post already mirrored is replaced: an edit, a deletion
    async fn put_all(&self, posts: &[Post]) -> Result<(), StoreError>;

    async fn find(&self, id: PostId) -> Result<Option<Post>, StoreError>;

    async fn find_all(&self, chat: ChatId, numbers: &[PostNumber])
    -> Result<Vec<Post>, StoreError>;

    async fn album(&self, chat: ChatId, album: AlbumId) -> Result<Vec<Post>, StoreError>;

    async fn newest(&self, chat: ChatId) -> Result<Option<PostNumber>, StoreError>;

    async fn oldest(&self, chat: ChatId) -> Result<Option<PostNumber>, StoreError>;

    async fn count(&self, chat: ChatId) -> Result<u64, StoreError>;

    async fn posted_since(&self, since: OffsetDateTime) -> Result<Vec<Post>, StoreError>;

    // the newest posts whose text says all the words
    async fn search(&self, words: &str, limit: u32) -> Result<Vec<Post>, StoreError>;
}

#[async_trait]
pub trait AdRepository: Send + Sync {
    // an ad already kept for its post is replaced by the reading of a newer revision
    async fn put_all(&self, ads: &[Ad]) -> Result<(), StoreError>;

    async fn find(&self, post: PostId) -> Result<Option<Ad>, StoreError>;

    async fn posted_since(&self, since: OffsetDateTime) -> Result<Vec<Ad>, StoreError>;
}
