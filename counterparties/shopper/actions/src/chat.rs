use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use shopper_domain::answer::Reaction;
use shopper_domain::candidate::Mark;
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::message::MessageId;
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Task, TaskLiveMessage, TaskShowing};
use shopper_domain::task_picks::ListingPicks;
use shopper_domain::task_search::TaskSearch;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChatError {
    #[error("the bot can't {doing}: {reason}")]
    Unavailable { doing: String, reason: String },
    #[error("the chat refuses to let the bot {doing}: {reason}")]
    Refused { doing: String, reason: String },
    #[error("the bot must wait {} s before it can {doing}", wait.as_secs())]
    Flooded { doing: String, wait: Duration },
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Stop,
    Watch,
    Unwatch,
    Mark {
        candidate: shopper_domain::candidate::CandidateNumber,
        mark: Mark,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Message {
        message: MessageId,
        name: String,
        username: Option<String>,
        words: Option<String>,
        replying_to: Option<MessageId>,
    },
    Press {
        id: PressId,
        message: MessageId,
        button: Button,
    },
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

#[async_trait]
pub trait Chat: Send + Sync {
    fn bot(&self) -> TelegramId;
    async fn say(&self, to: TelegramId, text: &str) -> Result<MessageId, ChatError>;
    async fn reply(
        &self,
        to: TelegramId,
        text: &str,
        reply_to: MessageId,
    ) -> Result<MessageId, ChatError>;
    async fn react(&self, message: MessageId, reaction: Reaction) -> Result<(), ChatError>;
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
    async fn show_task_picks(
        &self,
        task: &Task,
        picks: &ListingPicks,
        listings: &[Listing],
        photos: &HashMap<ListingNumber, Photo>,
    ) -> Result<Vec<TaskShowing>, ChatError>;
    async fn show_task_listings(
        &self,
        task: &Task,
        listings: &[&Listing],
        photos: &HashMap<ListingNumber, Photo>,
    ) -> Result<Vec<TaskShowing>, ChatError>;
    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError>;
    async fn leave(&self, group: GroupId) -> Result<(), ChatError>;
}
