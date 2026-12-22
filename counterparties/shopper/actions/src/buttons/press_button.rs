use counterparty::placing::port::Broker;
use shopper_domain::listing::{ListingNumber, Mark};
use shopper_domain::message::MessageId;
use shopper_domain::task::{Task, TaskId, TaskState};
use time::OffsetDateTime;
use tracing::warn;

use crate::chat::{Button, Chat, PressId};
use crate::repositories::{
    Batches, SessionRepository, StoreError, TaskLiveMessageRepository, TaskShowingRepository,
};
use crate::tasks::TaskTables;
use crate::tasks::stop_task::{StopTask, StopTaskError};
use crate::tasks::watch_task::{WatchTask, WatchTaskError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Stopped(TaskId),
    AlreadyStopped(TaskId),
    Marked(TaskId, ListingNumber, Mark),
    Unwatched(TaskId),
    Watched(TaskId),
    Unknown,
}

pub struct PressButton<'a> {
    tables: TaskTables<'a>,
    sessions: &'a dyn SessionRepository,
    live_messages: &'a dyn TaskLiveMessageRepository,
    showings: &'a dyn TaskShowingRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn Chat,
    broker: &'a dyn Broker,
}

impl<'a> PressButton<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        sessions: &'a dyn SessionRepository,
        live_messages: &'a dyn TaskLiveMessageRepository,
        showings: &'a dyn TaskShowingRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn Chat,
        broker: &'a dyn Broker,
    ) -> Self {
        Self {
            tables,
            sessions,
            live_messages,
            showings,
            batches,
            chat,
            broker,
        }
    }

    pub async fn run(
        &self,
        press: &PressId,
        message: MessageId,
        button: Button,
        now: OffsetDateTime,
    ) -> Result<Pressed, PressError> {
        let pressed = match button {
            Button::Stop => self.stop(message).await,
            Button::Mark { listing, mark } => self.mark(message, listing, mark).await,
            Button::Unwatch => self.watch(message, false, now).await,
            Button::Watch => self.watch(message, true, now).await,
        };

        let notice = match &pressed {
            Ok(Pressed::Stopped(_)) => "Stopped",
            Ok(Pressed::AlreadyStopped(_)) => "Already stopped",
            Ok(Pressed::Marked(_, _, Mark::Liked)) => "Liked",
            Ok(Pressed::Marked(_, _, Mark::Disliked)) => "Noted, it is out",
            Ok(Pressed::Watched(_)) => "Watching for new ones",
            Ok(Pressed::Unwatched(_)) => "Stopped watching",
            Ok(Pressed::Unknown) => "This button does nothing any more",
            Err(PressError::Watch(WatchTaskError::NothingToWatch(_))) => {
                "There is nothing to watch here yet"
            }
            Err(PressError::Watch(WatchTaskError::Over(_))) => "This is over, ask me to start anew",
            Err(PressError::Watch(
                WatchTaskError::Unknown(_) | WatchTaskError::Days(_) | WatchTaskError::Store(_),
            ))
            | Err(PressError::Stop(_) | PressError::Store(_)) => {
                "That didn't work, please try again in a little while"
            }
        };
        if let Err(error) = self.chat.answer_press(press, notice).await {
            warn!(%error, "a press is done, though the person isn't told");
        }

        pressed
    }

    async fn stop(&self, message: MessageId) -> Result<Pressed, PressError> {
        let Some(task) = self.pressed_task(message).await? else {
            return Ok(Pressed::Unknown);
        };
        if task.state() == TaskState::Stopped {
            return Ok(Pressed::AlreadyStopped(task.id()));
        }

        let stop = StopTask::new(
            self.tables.tasks,
            self.sessions,
            self.tables.schedules,
            self.batches,
        );
        let stopped = stop.run(task.person(), task.id()).await?;

        Ok(Pressed::Stopped(stopped.id()))
    }

    async fn mark(
        &self,
        message: MessageId,
        listing: ListingNumber,
        mark: Mark,
    ) -> Result<Pressed, PressError> {
        let showing = self.showings.find(message).await?;
        let shows = showing.is_some_and(|showing| showing.listings().contains(&listing));
        let Some(task) = self.pressed_task(message).await?.filter(|_| shows) else {
            return Ok(Pressed::Unknown);
        };

        self.tables.listings.set_mark(task.id(), listing, Some(mark)).await?;

        Ok(Pressed::Marked(task.id(), listing, mark))
    }

    async fn watch(
        &self,
        message: MessageId,
        watch: bool,
        now: OffsetDateTime,
    ) -> Result<Pressed, PressError> {
        let Some(task) = self.pressed_task(message).await? else {
            return Ok(Pressed::Unknown);
        };

        let changed = WatchTask::new(self.tables, self.batches, self.broker)
            .run(task.person(), task.id(), watch, None, None, now)
            .await?;

        Ok(match watch {
            true => Pressed::Watched(changed.id()),
            false => Pressed::Unwatched(changed.id()),
        })
    }

    // the task whose listing or live message the button is under, if it is the presser's own
    async fn pressed_task(&self, message: MessageId) -> Result<Option<Task>, StoreError> {
        let showing = self.showings.find(message).await?;
        let live = self.live_messages.find_by_message(message).await?;
        let shown = showing.map(|showing| showing.task());
        let Some(id) = shown.or(live.map(|live| live.task())) else {
            return Ok(None);
        };

        let task = self.tables.tasks.find(id).await?;
        Ok(task.filter(|task| task.person() == message.person()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PressError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Watch(#[from] WatchTaskError),
    #[error(transparent)]
    Stop(#[from] StopTaskError),
}
