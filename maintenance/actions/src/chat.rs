use async_trait::async_trait;
use maintenance_domain::conversation::Wrote;
use maintenance_domain::ids::{ChatMessage, PressToken};
use maintenance_domain::question::{Choice, Question};

use crate::repositories::StoreError;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the operator's chat can't {doing}: {reason}")]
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

// what the operator did in their chat with the bot
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Wrote(Wrote),
    // a press of a question's button; one whose data names no choice is acknowledged and passed over
    Pressed {
        press: PressToken,
        choice: Option<Choice>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HearError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// the operator's chat with the maintenance bot
#[async_trait]
pub trait OperatorChat: Send + Sync {
    async fn tell(&self, text: &str) -> Result<(), ChatError>;

    // a link drawn as a code to scan, under a caption
    async fn show_code(&self, link: &str, caption: &str) -> Result<(), ChatError>;

    // a question, with a button for each choice, or waiting for a reply
    async fn show(&self, question: &Question) -> Result<ChatMessage, ChatError>;

    // a question's message, with what it was answered in place of its buttons; a secret answer is never shown
    async fn settle(&self, question: &Question, answer: Option<&str>) -> Result<(), ChatError>;

    async fn wipe(&self, message: ChatMessage) -> Result<(), ChatError>;

    // a press stops waiting, with a line over the chat when there is something to say
    async fn acknowledge(&self, press: &PressToken, notice: Option<&str>) -> Result<(), ChatError>;
}
