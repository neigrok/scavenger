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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    words: String,
    reaction: Option<shopper_domain::answer::Reaction>,
}

impl Said {
    pub fn new(words: &str) -> Self {
        Self {
            words: words.to_owned(),
            reaction: None,
        }
    }
    pub fn with_reaction(self, reaction: Option<shopper_domain::answer::Reaction>) -> Self {
        Self { reaction, ..self }
    }
    pub fn words(&self) -> &str {
        &self.words
    }
    pub fn reaction(&self) -> Option<shopper_domain::answer::Reaction> {
        self.reaction
    }
}
