use crate::message::MessageId;

// whether an answer has reached its person: one kept but unsent goes out on the next try
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Unsent,
    // as this message, for those sent since it is kept; the bot it went through may be another than the one it answers
    Sent(Option<MessageId>),
    // the chat won't take it, however often it is tried
    Refused,
}

// what the shopper answered a person, to everything they wrote up to the message it names
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    answering: MessageId,
    text: String,
    delivery: Delivery,
}

impl Answer {
    pub fn new(answering: MessageId, text: &str) -> Self {
        Self {
            answering,
            text: text.to_owned(),
            delivery: Delivery::Unsent,
        }
    }

    pub fn with_delivery(self, delivery: Delivery) -> Self {
        Self { delivery, ..self }
    }

    pub fn sent(self, message: MessageId) -> Self {
        self.with_delivery(Delivery::Sent(Some(message)))
    }

    pub fn refused(self) -> Self {
        self.with_delivery(Delivery::Refused)
    }

    pub fn answering(&self) -> MessageId {
        self.answering
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn delivery(&self) -> Delivery {
        self.delivery
    }
}
