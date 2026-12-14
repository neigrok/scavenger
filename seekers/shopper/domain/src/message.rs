use crate::people::TelegramId;

// a message's number in its chat, as Telegram counts them: a chat's messages, either way, in the order written
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MessageNumber(i64);

impl MessageNumber {
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// whether the shopper has answered a message yet: those that come while it answers wait for the next answer
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageState {
    Waiting,
    Answered,
}

// what a person wrote to the shopper, in words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    person: TelegramId,
    number: MessageNumber,
    text: String,
    state: MessageState,
}

impl Message {
    pub fn new(person: TelegramId, number: MessageNumber, text: &str) -> Self {
        Self {
            person,
            number,
            text: text.to_owned(),
            state: MessageState::Waiting,
        }
    }

    pub fn with_state(self, state: MessageState) -> Self {
        Self { state, ..self }
    }

    pub fn answered(self) -> Self {
        self.with_state(MessageState::Answered)
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn number(&self) -> MessageNumber {
        self.number
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn state(&self) -> MessageState {
        self.state
    }
}
