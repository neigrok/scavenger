use async_trait::async_trait;
use counterparty::taking::look::LookError;
use researcher_domain::conclusion::Researched;
use researcher_domain::dossier::Dossier;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a round of research went wrong: {reason}")]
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

impl From<ResearchError> for LookError {
    fn from(error: ResearchError) -> Self {
        LookError::new(&error.to_string())
    }
}

// reads a round's dossier, and asks for more or concludes
#[async_trait]
pub trait Researcher: Send + Sync {
    async fn research(&self, dossier: &Dossier) -> Result<Researched, ResearchError>;
}
