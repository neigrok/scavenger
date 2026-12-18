use crate::people::TelegramId;

// a message's number in its chat, as its bot counts them: another bot numbers its chats anew, from 1, so a number says
// nothing of the order of the talk
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageNumber(i64);

impl MessageNumber {
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// a message as Telegram knows it: in the chat of a person with a bot, by its number there
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageId {
    bot: TelegramId,
    person: TelegramId,
    number: MessageNumber,
}

impl MessageId {
    pub fn new(bot: TelegramId, person: TelegramId, number: MessageNumber) -> Self {
        Self {
            bot,
            person,
            number,
        }
    }

    pub fn bot(self) -> TelegramId {
        self.bot
    }

    pub fn person(self) -> TelegramId {
        self.person
    }

    pub fn number(self) -> MessageNumber {
        self.number
    }
}

// what a person wrote to the shopper, in words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    id: MessageId,
    text: String,
    // the message of their chat it replies to
    replying_to: Option<MessageId>,
}

impl Message {
    pub fn new(id: MessageId, text: &str) -> Self {
        Self {
            id,
            text: text.to_owned(),
            replying_to: None,
        }
    }

    pub fn with_replying_to(self, replying_to: Option<MessageId>) -> Self {
        Self {
            replying_to,
            ..self
        }
    }

    pub fn id(&self) -> MessageId {
        self.id
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn replying_to(&self) -> Option<MessageId> {
        self.replying_to
    }
}
