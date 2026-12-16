use std::time::Duration;

use async_trait::async_trait;
use shopper_domain::card::{Card, CardFace};
use shopper_domain::judgment::Mark;
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChatError {
    // tried again later, it may work
    #[error("the bot can't {doing}: {reason}")]
    Unavailable { doing: String, reason: String },
    // tried again, it would be refused again
    #[error("the chat refuses to let the bot {doing}: {reason}")]
    Refused { doing: String, reason: String },
    #[error("the bot must wait {} s before it can {doing}", wait.as_secs())]
    Flooded { doing: String, wait: Duration },
}

// a group or a channel the bot is in, which the shopper doesn't serve
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupId(i64);

impl GroupId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// a press of a card's button, which the person's app waits to see answered
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PressId(String);

impl PressId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// what the bot heard, in the shopper's words: the Bot API's stay in the chat crate
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    // someone wrote in their own chat with the bot; a sticker, or a photo without a caption, has no words
    Message {
        from: TelegramId,
        number: MessageNumber,
        words: Option<String>,
        replying_to: Option<MessageNumber>,
    },
    // someone pressed ✅ or ❌ on a card, which is a message in their chat
    Press {
        id: PressId,
        from: TelegramId,
        card: MessageNumber,
        mark: Mark,
    },
    // a group or a channel the bot was added to, or was written to in
    Group(GroupId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    name: String,
    media_type: String,
    bytes: Vec<u8>,
}

impl Photo {
    pub fn new(name: &str, media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            bytes,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

// the bot, as the shopper talks through it
#[async_trait]
pub trait Chat: Send + Sync {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError>;

    // shows an item with its buttons, and returns the message it is shown as
    async fn show(
        &self,
        to: TelegramId,
        face: &CardFace,
        photo: Option<&Photo>,
    ) -> Result<MessageNumber, ChatError>;

    // has a card's buttons tell what its person pressed
    async fn mark(&self, card: &Card, mark: Mark) -> Result<(), ChatError>;

    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError>;

    async fn leave(&self, group: GroupId) -> Result<(), ChatError>;
}
