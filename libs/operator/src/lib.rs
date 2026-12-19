pub mod maintenance;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

use async_trait::async_trait;

// answered in words, or by pressing one of its choices
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    text: String,
    choices: Vec<String>,
    secret: bool,
}

impl Question {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            choices: Vec::new(),
            secret: false,
        }
    }

    pub fn with_choices(self, choices: &[&str]) -> Self {
        Self {
            choices: choices.iter().map(|choice| (*choice).to_owned()).collect(),
            ..self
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

    pub fn choices(&self) -> &[String] {
        &self.choices
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }
}

// what the operator said to a service on their own: a command it named, with the words after it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    name: String,
    words: String,
}

impl Command {
    pub fn new(name: &str, words: &str) -> Self {
        Self {
            name: name.to_owned(),
            words: words.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn words(&self) -> &str {
        &self.words
    }
}

// what the operator said to a service that nobody waited for: the answer to a question it put, or a command
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Answer { key: String, answer: String },
    Command(Command),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OperatorError {
    #[error("maintenance can't be reached at {address}: {reason}")]
    Unreachable { address: String, reason: String },
    #[error("maintenance refused to {doing}: {message}")]
    Refused { doing: String, message: String },
    #[error("the operator's chat stopped being listened to before the operator answered")]
    Gone,
}

// the person who runs the system: told what happens, shown what to scan, asked what only they know
#[async_trait]
pub trait Operator: Send + Sync {
    async fn tell(&self, text: &str) -> Result<(), OperatorError>;

    async fn show_code(&self, link: &str, caption: &str) -> Result<(), OperatorError>;

    // waits for the answer, which comes as the operator's chat is listened to
    async fn ask(&self, question: &Question) -> Result<String, OperatorError>;

    // asks without waiting: put again by its key, it is the same question, and its answer comes once, as said
    async fn put(&self, key: &str, question: &Question) -> Result<(), OperatorError>;
}
