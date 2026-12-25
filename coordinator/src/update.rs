use serde_json::Value;

use crate::error::Error;

// a message, by its chat and its number there
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageKey {
    chat: i64,
    number: i64,
}

impl MessageKey {
    pub fn new(chat: i64, number: i64) -> Self {
        Self { chat, number }
    }

    pub fn read(message: &Value) -> Option<Self> {
        let chat = message["chat"]["id"].as_i64()?;
        let number = message["message_id"].as_i64()?;

        Some(Self::new(chat, number))
    }

    pub fn chat(self) -> i64 {
        self.chat
    }

    pub fn number(self) -> i64 {
        self.number
    }
}

// what happened in a chat, kept as Telegram wrote it so that a shopper reads it as if it came from there
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    id: i64,
    body: Value,
}

impl Update {
    pub fn new(body: Value) -> Result<Self, Error> {
        let Some(id) = body["update_id"].as_i64() else {
            return Err(Error::Telegram(
                "it sent an update without a number".to_owned(),
            ));
        };

        Ok(Self { id, body })
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn body(&self) -> &Value {
        &self.body
    }

    // the message the person wrote
    pub fn written(&self) -> Option<MessageKey> {
        MessageKey::read(&self.body["message"])
    }

    // the message it is about: the one replied to, or the one whose button was pressed
    pub fn about(&self) -> Option<MessageKey> {
        let replied = self.written().and_then(|written| {
            let number = self.body["message"]["reply_to_message"]["message_id"].as_i64()?;
            Some(MessageKey::new(written.chat(), number))
        });

        replied.or_else(|| MessageKey::read(&self.body["callback_query"]["message"]))
    }
}
