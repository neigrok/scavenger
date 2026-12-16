use async_trait::async_trait;
use shopper_domain::message::MessageNumber;
use shopper_domain::people::Person;
use shopper_domain::request::Request;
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

// what the agent is given for a turn: the person, the newest lines of their chat and their requests as they stand
pub struct Briefing<'a> {
    person: &'a Person,
    lines: Vec<Line<'a>>,
    // the first message the turn answers, by which the turn is told from every other
    first: MessageNumber,
    requests: &'a [Request],
}

impl<'a> Briefing<'a> {
    pub fn new(
        person: &'a Person,
        lines: Vec<Line<'a>>,
        first: MessageNumber,
        requests: &'a [Request],
    ) -> Self {
        Self {
            person,
            lines,
            first,
            requests,
        }
    }

    pub fn person(&self) -> &'a Person {
        self.person
    }

    pub fn lines(&self) -> &[Line<'a>] {
        &self.lines
    }

    pub fn first(&self) -> MessageNumber {
        self.first
    }

    pub fn requests(&self) -> &'a [Request] {
        self.requests
    }
}

// the one who talks: given a briefing, the words to answer the person with
#[async_trait]
pub trait Agent: Send + Sync {
    async fn take_turn(&self, briefing: &Briefing<'_>) -> Result<String, AgentError>;
}
