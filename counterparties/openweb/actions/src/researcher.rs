use async_trait::async_trait;
use counterparty::taking::look::LookError;
use openweb_domain::inquiry::Inquiry;
use openweb_domain::report::{Report, Unfinished};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct ResearchError {
    reason: String,
}

impl ResearchError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

impl From<Unfinished> for ResearchError {
    fn from(error: Unfinished) -> Self {
        Self::new(&error.to_string())
    }
}

impl From<ResearchError> for LookError {
    fn from(error: ResearchError) -> Self {
        LookError::new(&error.to_string())
    }
}

// searches the open web for what an inquiry wants to know
#[async_trait]
pub trait Researcher: Send + Sync {
    async fn research(&self, inquiry: &Inquiry) -> Result<Report, ResearchError>;
}
