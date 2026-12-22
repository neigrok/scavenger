use shopper_domain::answer::{Reaction, Showing};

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

// why a session's turn ended without words
#[derive(Debug, thiserror::Error)]
pub enum TurnFailure {
    #[error("{0}")]
    Model(#[from] AgentError),
    #[error("a step of the turn can't be kept: {0}")]
    Journal(String),
}

// what an agent's turn came to: its words, a reaction, and what is shown after them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    words: String,
    reaction: Option<Reaction>,
    showings: Vec<Showing>,
}

impl Said {
    pub fn new(words: &str) -> Self {
        Self {
            words: words.to_owned(),
            reaction: None,
            showings: Vec::new(),
        }
    }

    pub fn with_reaction(self, reaction: Option<Reaction>) -> Self {
        Self { reaction, ..self }
    }

    pub fn with_showings(self, showings: Vec<Showing>) -> Self {
        Self { showings, ..self }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn reaction(&self) -> Option<Reaction> {
        self.reaction
    }

    pub fn showings(&self) -> &[Showing] {
        &self.showings
    }

    pub fn is_blank(&self) -> bool {
        self.words.trim().is_empty() && self.reaction.is_none() && self.showings.is_empty()
    }
}
