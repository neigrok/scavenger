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

// what a person wrote to the shopper, in words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    person: TelegramId,
    number: MessageNumber,
    text: String,
    // the message of their chat it replies to
    replying_to: Option<MessageNumber>,
}

impl Message {
    pub fn new(person: TelegramId, number: MessageNumber, text: &str) -> Self {
        Self {
            person,
            number,
            text: text.to_owned(),
            replying_to: None,
        }
    }

    pub fn with_replying_to(self, replying_to: Option<MessageNumber>) -> Self {
        Self {
            replying_to,
            ..self
        }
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

    pub fn replying_to(&self) -> Option<MessageNumber> {
        self.replying_to
    }
}
