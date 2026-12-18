use crate::candidate::CandidateNumber;
use crate::errand::ErrandId;
use crate::message::MessageId;

// a message in which a person was shown some of an errand's candidates: a press in it or a reply to it is about them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Showing {
    message: MessageId,
    errand: ErrandId,
    candidates: Vec<CandidateNumber>,
}

impl Showing {
    pub fn new(message: MessageId, errand: ErrandId, candidates: Vec<CandidateNumber>) -> Self {
        Self {
            message,
            errand,
            candidates,
        }
    }

    pub fn message(&self) -> MessageId {
        self.message
    }

    pub fn errand(&self) -> ErrandId {
        self.errand
    }

    pub fn candidates(&self) -> &[CandidateNumber] {
        &self.candidates
    }
}

// the one message that shows how an errand is going, edited as it goes: only the bot that sent it can
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveMessage {
    errand: ErrandId,
    message: MessageId,
    // drawn for the last time: its errand goes nowhere from there, unless its goal changes
    is_settled: bool,
}

impl LiveMessage {
    pub fn new(errand: ErrandId, message: MessageId) -> Self {
        Self {
            errand,
            message,
            is_settled: false,
        }
    }

    pub fn with_settled(self, is_settled: bool) -> Self {
        Self { is_settled, ..self }
    }

    pub fn errand(&self) -> ErrandId {
        self.errand
    }

    pub fn message(&self) -> MessageId {
        self.message
    }

    pub fn is_settled(&self) -> bool {
        self.is_settled
    }
}
