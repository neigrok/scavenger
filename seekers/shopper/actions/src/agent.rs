use async_trait::async_trait;
use shopper_domain::card::Card;
use shopper_domain::judgment::Judgments;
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

// what the agent is given for a turn: the person, the newest lines of their chat, their requests with how the items
// found for them stand, and the cards they were shown
pub struct Briefing<'a> {
    person: &'a Person,
    lines: Vec<Line<'a>>,
    // the first message the turn answers, by which the turn is told from every other
    first: MessageNumber,
    requests: &'a [Request],
    judgments: &'a Judgments,
    cards: &'a [Card],
}

impl<'a> Briefing<'a> {
    pub fn new(
        person: &'a Person,
        lines: Vec<Line<'a>>,
        first: MessageNumber,
        requests: &'a [Request],
        judgments: &'a Judgments,
        cards: &'a [Card],
    ) -> Self {
        Self {
            person,
            lines,
            first,
            requests,
            judgments,
            cards,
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

    pub fn judgments(&self) -> &'a Judgments {
        self.judgments
    }

    pub fn cards(&self) -> &'a [Card] {
        self.cards
    }
}

// the one who talks: given a briefing, the words to answer the person with
#[async_trait]
pub trait Agent: Send + Sync {
    async fn take_turn(&self, briefing: &Briefing<'_>) -> Result<String, AgentError>;
}
