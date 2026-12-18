use std::fmt;

use crate::post::PostNumber;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChatId(i64);

impl ChatId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

impl fmt::Display for ChatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// a public group or channel the counterparty watches, known by its @username
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    id: ChatId,
    username: String,
    title: String,
    history: History,
    caught_up: Option<PostNumber>,
}

// how much of a chat's past is mirrored: its whole history once the walk back reaches the first post
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    Walking,
    Complete,
}

impl Chat {
    pub fn new(id: ChatId, username: &str, title: &str) -> Self {
        Self {
            id,
            username: username.trim_start_matches('@').to_owned(),
            title: title.to_owned(),
            history: History::Walking,
            caught_up: None,
        }
    }

    pub fn with_history(self, history: History) -> Self {
        Self { history, ..self }
    }

    pub fn with_caught_up(self, caught_up: PostNumber) -> Self {
        Self {
            caught_up: Some(caught_up),
            ..self
        }
    }

    // the chat as Telegram names it now, keeping how far it is mirrored
    pub fn with_names(self, username: &str, title: &str) -> Self {
        Self {
            username: username.trim_start_matches('@').to_owned(),
            title: title.to_owned(),
            ..self
        }
    }

    pub fn id(&self) -> ChatId {
        self.id
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    // where one of its posts is read: https://t.me/baraholkadubae/20
    pub fn post_url(&self, number: PostNumber) -> String {
        format!("https://t.me/{}/{number}", self.username)
    }

    pub fn history(&self) -> History {
        self.history
    }

    // the newest post up to which nothing is missing: live posts newer than it may have gaps below them
    pub fn caught_up(&self) -> Option<PostNumber> {
        self.caught_up
    }
}
