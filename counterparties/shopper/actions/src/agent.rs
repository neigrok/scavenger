use async_trait::async_trait;
use shopper_domain::answer::Reaction;
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::Errand;
use shopper_domain::message::MessageId;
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

// a message that told of an errand: what it showed of it, or nothing for its live message
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    message: MessageId,
    errand: Errand,
    candidates: Vec<CandidateNumber>,
}

impl Shown {
    pub fn new(message: MessageId, errand: Errand, candidates: Vec<CandidateNumber>) -> Self {
        Self {
            message,
            errand,
            candidates,
        }
    }

    pub fn message(&self) -> MessageId {
        self.message
    }

    pub fn errand(&self) -> &Errand {
        &self.errand
    }

    pub fn candidates(&self) -> &[CandidateNumber] {
        &self.candidates
    }
}

// what the agent is given for a turn, which is what a person would have in mind: the newest lines of the chat, the
// errands open now, and what was shown lately or is replied to
pub struct Briefing<'a> {
    person: &'a Person,
    lines: Vec<Line<'a>>,
    // the first message the turn answers, by which the turn is told from every other
    first: MessageId,
    open: &'a [Errand],
    shown: &'a [Shown],
}

impl<'a> Briefing<'a> {
    pub fn new(
        person: &'a Person,
        lines: Vec<Line<'a>>,
        first: MessageId,
        open: &'a [Errand],
        shown: &'a [Shown],
    ) -> Self {
        Self {
            person,
            lines,
            first,
            open,
            shown,
        }
    }

    pub fn person(&self) -> &'a Person {
        self.person
    }

    pub fn lines(&self) -> &[Line<'a>] {
        &self.lines
    }

    pub fn first(&self) -> MessageId {
        self.first
    }

    pub fn open(&self) -> &'a [Errand] {
        self.open
    }

    pub fn shown(&self) -> &'a [Shown] {
        self.shown
    }
}

// what the agent answers a person with: words, a reaction on the newest of their messages, or both
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    words: String,
    reaction: Option<Reaction>,
}

impl Said {
    pub fn new(words: &str) -> Self {
        Self {
            words: words.to_owned(),
            reaction: None,
        }
    }

    pub fn with_reaction(self, reaction: Option<Reaction>) -> Self {
        Self { reaction, ..self }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn reaction(&self) -> Option<Reaction> {
        self.reaction
    }
}

// the one who talks: given a briefing, what to answer the person with
#[async_trait]
pub trait Agent: Send + Sync {
    async fn take_turn(&self, briefing: &Briefing<'_>) -> Result<Said, AgentError>;
}
