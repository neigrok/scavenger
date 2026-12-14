use serde::Deserialize;

// a chat as Telegram numbers it: a person's private chat by their own id, a group by a negative one
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ChatId(i64);

impl ChatId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// a message, numbered within its chat
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct MessageId(i64);

impl MessageId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// a person on Telegram, the same in every chat
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct UserId(i64);

impl UserId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// an update, numbered in the order Telegram received it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct UpdateId(i64);

impl UpdateId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// a press of a button, which the person's app waits to see answered
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct PressId(String);

impl PressId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
