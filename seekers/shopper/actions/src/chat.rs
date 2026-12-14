use async_trait::async_trait;
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the bot can't {doing}: {reason}")]
pub struct ChatError {
    doing: String,
    reason: String,
}

impl ChatError {
    pub fn new(doing: &str, reason: &str) -> Self {
        Self {
            doing: doing.to_owned(),
            reason: reason.to_owned(),
        }
    }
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

// what the bot heard, in the shopper's words: the Bot API's stay in the chat crate
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    // someone wrote in their own chat with the bot; a sticker, or a photo without a caption, has no words
    Message {
        from: TelegramId,
        number: MessageNumber,
        words: Option<String>,
    },
    // a group or a channel the bot was added to, or was written to in
    Group(GroupId),
}

// the bot, as the shopper talks through it
#[async_trait]
pub trait Chat: Send + Sync {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError>;

    async fn leave(&self, group: GroupId) -> Result<(), ChatError>;
}
