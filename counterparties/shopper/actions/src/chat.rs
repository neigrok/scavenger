use std::time::Duration;

use async_trait::async_trait;
use shopper_domain::answer::Reaction;
use shopper_domain::listing::Listing;
use shopper_domain::message::MessageId;
use shopper_domain::people::TelegramId;
use shopper_domain::task::{PlanMark, Task, TaskLiveMessage, TaskState};
use shopper_domain::watch::WatchCadence;
use time::OffsetDateTime;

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
pub enum Heard {
    Message {
        message: MessageId,
        name: String,
        username: Option<String>,
        words: Option<String>,
        replying_to: Option<MessageId>,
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

// how far a task is, as its person is told while it goes on
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    // the step of its plan it is on, once it has one
    Doing(Option<String>),
    Watching {
        cadence: Option<WatchCadence>,
        until: Option<OffsetDateTime>,
    },
    Reported,
    Stopped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskLive {
    title: String,
    progress: Progress,
}

impl TaskLive {
    pub fn new(task: &Task) -> Self {
        let progress = match task.state() {
            TaskState::Working | TaskState::Waiting => {
                let mut steps = task.plan().steps().iter();
                let doing = steps.find(|step| step.mark() == PlanMark::Doing);
                Progress::Doing(doing.map(|step| step.text().to_owned()))
            }
            TaskState::Watching => Progress::Watching {
                cadence: task.watch_cadence(),
                until: task.watch_until(),
            },
            TaskState::Reported => Progress::Reported,
            TaskState::Stopped => Progress::Stopped,
            TaskState::Failed => Progress::Failed,
        };

        Self {
            title: task.title().to_owned(),
            progress,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }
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
    async fn show_task_listing(
        &self,
        task: &Task,
        listing: &Listing,
        photo: Option<&Photo>,
    ) -> Result<(), ChatError>;
    async fn leave(&self, group: GroupId) -> Result<(), ChatError>;
}
