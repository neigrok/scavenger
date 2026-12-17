use crate::message::MessageNumber;
use crate::people::TelegramId;

// whether an answer has reached its person: one kept but unsent goes out on the next try
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Unsent,
    // as this message of their chat, for those sent since it is kept
    Sent(Option<MessageNumber>),
    // the chat won't take it, however often it is tried
    Refused,
}

// what the shopper answered a person, to everything they wrote up to the message it names
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    person: TelegramId,
    answering: MessageNumber,
    text: String,
    delivery: Delivery,
}

impl Answer {
    pub fn new(person: TelegramId, answering: MessageNumber, text: &str) -> Self {
        Self {
            person,
            answering,
            text: text.to_owned(),
            delivery: Delivery::Unsent,
        }
    }

    pub fn with_delivery(self, delivery: Delivery) -> Self {
        Self { delivery, ..self }
    }

    pub fn sent(self, message: MessageNumber) -> Self {
        self.with_delivery(Delivery::Sent(Some(message)))
    }

    pub fn refused(self) -> Self {
        self.with_delivery(Delivery::Refused)
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn answering(&self) -> MessageNumber {
        self.answering
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn delivery(&self) -> Delivery {
        self.delivery
    }
}
