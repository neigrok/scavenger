pub mod telegram_bot;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

use async_trait::async_trait;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    text: String,
    secret: bool,
}

impl Question {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            secret: false,
        }
    }

    // the answer is wiped from the chat once it is read: a password, a login code
    pub fn secret(self) -> Self {
        Self {
            secret: true,
            ..self
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OperatorError {
    #[error("the bot can't reach Telegram: {reason}")]
    Unreachable { reason: String },
    #[error("Telegram refused the bot's {call}: {description}")]
    Refused { call: String, description: String },
    #[error("the code can't be drawn: {reason}")]
    Undrawable { reason: String },
    #[error("the bot stopped listening before the operator answered")]
    Gone,
}

// the person who runs a bot: told what happens, shown what to scan, asked what only they know
#[async_trait]
pub trait Operator: Send + Sync {
    async fn tell(&self, text: &str) -> Result<(), OperatorError>;

    async fn show_code(&self, link: &str, caption: &str) -> Result<(), OperatorError>;

    async fn ask(&self, question: &Question) -> Result<String, OperatorError>;
}
