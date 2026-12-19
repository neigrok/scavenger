use async_trait::async_trait;
use counterparty::taking::look::LookError;
use reddit_domain::search::Query;
use reddit_domain::thread::{Post, Reply};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct RedditError {
    reason: String,
}

impl RedditError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

impl From<RedditError> for LookError {
    fn from(error: RedditError) -> Self {
        LookError::new(&format!("Reddit: {error}"))
    }
}

// Reddit as a reader sees it, kept in an archive: the posts a search finds, and the replies under a post
#[async_trait]
pub trait Reddit: Send + Sync {
    // the posts that hold the query's words, in the archive's order
    async fn search(&self, query: &Query) -> Result<Vec<Post>, RedditError>;

    // the posts with their replies counted as they stand now, where the archive knows them
    async fn recount(&self, posts: &[Post]) -> Result<Vec<Post>, RedditError>;

    // the replies under the post, in no order: each names what it answers
    async fn replies(&self, post: &Post) -> Result<Vec<Reply>, RedditError>;
}
