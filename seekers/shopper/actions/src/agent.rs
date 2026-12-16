use async_trait::async_trait;
use shopper_domain::people::Person;
use shopper_domain::transcript::Line;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the agent's turn failed: {reason}")]
pub struct AgentError {
    reason: String,
}

impl AgentError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// the one who talks: given a person and the newest lines of their chat, the words to answer them with
#[async_trait]
pub trait Agent: Send + Sync {
    async fn take_turn(&self, person: &Person, chat: &[Line<'_>]) -> Result<String, AgentError>;
}
