use async_trait::async_trait;
use counterparty::taking::look::LookError;
use counterparty_domain::report::{Inquiry, Report, Unfinished};
use youtube_domain::watched::Watched;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct ViewError {
    reason: String,
}

impl ViewError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

impl From<Unfinished> for ViewError {
    fn from(error: Unfinished) -> Self {
        Self::new(&error.to_string())
    }
}

impl From<ViewError> for LookError {
    fn from(error: ViewError) -> Self {
        LookError::new(&error.to_string())
    }
}

// decides what to search YouTube for, and tells what the videos watched say to an inquiry's questions
#[async_trait]
pub trait Viewer: Send + Sync {
    // what the questions call for, beside the thing itself
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<String>, ViewError>;

    // each question answered with claims that stand on the videos
    async fn report(&self, inquiry: &Inquiry, watched: &Watched) -> Result<Report, ViewError>;
}
