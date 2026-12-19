use async_trait::async_trait;
use counterparty::taking::look::LookError;
use counterparty_domain::report::{Inquiry, Report, Unfinished};
use reddit_domain::read::ThreadsRead;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct ReadError {
    reason: String,
}

impl ReadError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

impl From<Unfinished> for ReadError {
    fn from(error: Unfinished) -> Self {
        Self::new(&error.to_string())
    }
}

impl From<ReadError> for LookError {
    fn from(error: ReadError) -> Self {
        LookError::new(&error.to_string())
    }
}

// decides what to search Reddit for, and tells what the threads read say to an inquiry's questions
#[async_trait]
pub trait Reader: Send + Sync {
    // what the questions call for, beside the thing itself
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<String>, ReadError>;

    // each question answered with claims that stand on the threads
    async fn report(&self, inquiry: &Inquiry, read: &ThreadsRead) -> Result<Report, ReadError>;
}
