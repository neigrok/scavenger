use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use shopper_domain::answer::Reaction;
use shopper_domain::candidate::{Candidate, CandidateNumber, Mark};
use shopper_domain::errand::Errand;
use shopper_domain::message::MessageId;
use shopper_domain::people::TelegramId;
use shopper_domain::picks::{Ending, Picks};
use shopper_domain::progress::Progress;
use shopper_domain::showing::{LiveMessage, Showing};
use shopper_domain::task::{Task, TaskLiveMessage};
use shopper_domain::task_search::TaskSearch;
use shopper_domain::watch::Round;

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

// a press of a button, which the person's app waits to see answered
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

// what a button the shopper put in its messages is for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    // under an errand's live message
    Stop,
    // under what an errand came to, and under its live message once a watch is over
    Watch,
    // under its live message while it is watched
    Unwatch,
    // beside a candidate shown
    Mark {
        candidate: CandidateNumber,
        mark: Mark,
    },
}

// what the bot heard, in the shopper's words: the Bot API's stay in the chat crate
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    // someone wrote in their own chat with the bot; a sticker, or a photo without a caption, has no words
    Message {
        message: MessageId,
        name: String,
        username: Option<String>,
        words: Option<String>,
        replying_to: Option<MessageId>,
    },
    // someone pressed a button in a message of their chat
    Press {
        id: PressId,
        message: MessageId,
        button: Button,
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

// a task's live message as it is drawn: its plan, its searches and how many listings each source has found
#[derive(Clone, Debug)]
pub struct TaskLive {
    pub task: Task,
    pub searches: Vec<TaskSearch>,
    pub counts: Vec<(
        shopper_domain::search::OrderId,
        shopper_domain::search::CounterpartyId,
        usize,
    )>,
}

// the bot, as the shopper talks through it; what it sends is known by its message after
#[async_trait]
pub trait Chat: Send + Sync {
    // its own account, whose chats hold what it sends: a message of another bot's chat it can't change
    fn bot(&self) -> TelegramId;

    async fn say(&self, to: TelegramId, text: &str) -> Result<MessageId, ChatError>;

    // shows a reaction on a person's message, in place of any before it
    async fn react(&self, message: MessageId, reaction: Reaction) -> Result<(), ChatError>;

    async fn show_progress(
        &self,
        to: TelegramId,
        progress: &Progress,
    ) -> Result<MessageId, ChatError>;

    async fn redraw_progress(
        &self,
        live: &LiveMessage,
        progress: &Progress,
    ) -> Result<(), ChatError>;

    // what an errand came to, in a message of its own and one for each pick, with its photo: each message as what it
    // shows, in the order sent
    async fn show_ending(
        &self,
        errand: &Errand,
        ending: &Ending,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<Vec<Showing>, ChatError>;

    // what a round of an errand's watch found that beats what its person had, as an ending is shown
    async fn show_news(
        &self,
        errand: &Errand,
        round: &Round,
        picks: &Picks,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<Vec<Showing>, ChatError>;

    // things on offer as they are, with no judgement on them
    async fn show_candidates(
        &self,
        to: TelegramId,
        candidates: &[&Candidate],
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<MessageId, ChatError>;

    async fn show_task_live(
        &self,
        to: TelegramId,
        reply_to: MessageId,
        live: &TaskLive,
    ) -> Result<MessageId, ChatError>;

    async fn redraw_task_live(
        &self,
        message: &TaskLiveMessage,
        live: &TaskLive,
    ) -> Result<(), ChatError>;

    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError>;

    async fn leave(&self, group: GroupId) -> Result<(), ChatError>;
}
