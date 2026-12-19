use crate::ids::{ClientId, CommandName, QuestionKey, SaidId};

// what the operator said to a client
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    // the answer to one of its questions
    Answer { key: QuestionKey, answer: String },
    // one of its commands, with the words written after it
    Command { name: CommandName, words: String },
}

// something the operator said to a client, kept until the client has read it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    id: SaidId,
    to: ClientId,
    what: What,
}

impl Said {
    pub fn new(id: SaidId, to: ClientId, what: What) -> Self {
        Self { id, to, what }
    }

    pub fn id(&self) -> SaidId {
        self.id
    }

    pub fn to(&self) -> &ClientId {
        &self.to
    }

    pub fn what(&self) -> &What {
        &self.what
    }
}
