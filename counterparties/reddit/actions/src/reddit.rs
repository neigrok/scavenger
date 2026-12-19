use async_trait::async_trait;
use counterparty::taking::look::LookError;
use reddit_domain::thread::{Found, Thread};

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

// Reddit as a reader sees it: what a search shows, and what is said in a thread
#[async_trait]
pub trait Reddit: Send + Sync {
    // the threads a search shows, in its order
    async fn search(&self, query: &str) -> Result<Vec<Found>, RedditError>;

    // the thread with its post and its replies
    async fn read(&self, found: &Found) -> Result<Thread, RedditError>;
}
