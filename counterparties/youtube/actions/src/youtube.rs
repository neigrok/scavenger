use async_trait::async_trait;
use counterparty::taking::look::LookError;
use youtube_domain::video::{Found, Video};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct YouTubeError {
    reason: String,
}

impl YouTubeError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

impl From<YouTubeError> for LookError {
    fn from(error: YouTubeError) -> Self {
        LookError::new(&format!("YouTube: {error}"))
    }
}

// YouTube as a viewer sees it: what a search shows, and what is said in a video
#[async_trait]
pub trait YouTube: Send + Sync {
    // the videos a search shows, in its order
    async fn search(&self, query: &str) -> Result<Vec<Found>, YouTubeError>;

    // the video with what is said in it, or none when it has no captions to read
    async fn watch(&self, found: &Found) -> Result<Option<Video>, YouTubeError>;
}
