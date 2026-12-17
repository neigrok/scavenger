use crate::candidate::CandidateNumber;
use crate::errand::ErrandId;
use crate::message::MessageNumber;
use crate::people::TelegramId;

// a message in which a person was shown some of an errand's candidates: a press in it or a reply to it is about them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Showing {
    person: TelegramId,
    message: MessageNumber,
    errand: ErrandId,
    candidates: Vec<CandidateNumber>,
}

impl Showing {
    pub fn new(
        person: TelegramId,
        message: MessageNumber,
        errand: ErrandId,
        candidates: Vec<CandidateNumber>,
    ) -> Self {
        Self {
            person,
            message,
            errand,
            candidates,
        }
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn message(&self) -> MessageNumber {
        self.message
    }

    pub fn errand(&self) -> ErrandId {
        self.errand
    }

    pub fn candidates(&self) -> &[CandidateNumber] {
        &self.candidates
    }
}

// the one message that shows how an errand is going, edited as it goes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveMessage {
    errand: ErrandId,
    person: TelegramId,
    message: MessageNumber,
    // drawn for the last time: its errand goes nowhere from there, unless its goal changes
    is_settled: bool,
}

impl LiveMessage {
    pub fn new(errand: ErrandId, person: TelegramId, message: MessageNumber) -> Self {
        Self {
            errand,
            person,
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

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn message(&self) -> MessageNumber {
        self.message
    }

    pub fn is_settled(&self) -> bool {
        self.is_settled
    }
}
