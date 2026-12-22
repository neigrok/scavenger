use counterparty::placing::port::Broker;
use shopper_domain::candidate::Mark;
use shopper_domain::listing::ListingNumber as Number;
use shopper_domain::message::MessageId;
use shopper_domain::task::{TaskId, TaskState};
use time::OffsetDateTime;

use crate::chat::{Button, Chat, PressId};
use crate::repositories::{
    Batches, SessionRepository, StoreError, TaskLiveMessageRepository, TaskShowingRepository,
};
use crate::tasks::TaskTables;
use crate::tasks::stop_task::StopTask;
use crate::tasks::watch_task::WatchTask;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Stopped(TaskId),
    AlreadyStopped(TaskId),
    Marked(TaskId, Number, Mark),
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
        match button {
            Button::Stop => self.stop(press, message).await,
            Button::Mark { candidate, mark } => {
                self.mark(press, message, candidate.value(), mark).await
            }
            Button::Unwatch => self.unwatch(press, message).await,
            Button::Watch => self.watch(press, message, now).await,
        }
    }

    async fn stop(&self, press: &PressId, message: MessageId) -> Result<Pressed, PressError> {
        let Some(live) = self.live_messages.find_by_message(message).await? else {
            return Ok(Pressed::Unknown);
        };
        let Some(task) = self.tables.tasks.find(live.task()).await? else {
            return Ok(Pressed::Unknown);
        };
        if task.person() != message.person() {
            return Ok(Pressed::Unknown);
        }
        if task.state() == TaskState::Stopped {
            let _ = self.chat.answer_press(press, "Already stopped").await;
            return Ok(Pressed::AlreadyStopped(task.id()));
        }
        let stopped = StopTask::new(
            self.tables.tasks,
            self.sessions,
            self.tables.schedules,
            self.batches,
        )
        .run(task.person(), task.id())
        .await?;
        let _ = self.chat.answer_press(press, "Stopped").await;
        Ok(Pressed::Stopped(stopped.id()))
    }

    async fn mark(
        &self,
        press: &PressId,
        message: MessageId,
        number: u32,
        mark: Mark,
    ) -> Result<Pressed, PressError> {
        let Some(showing) = self.showings.find(message).await? else {
            return Ok(Pressed::Unknown);
        };
        let Some(task) = self.tables.tasks.find(showing.task()).await? else {
            return Ok(Pressed::Unknown);
        };
        if task.person() != message.person() {
            return Ok(Pressed::Unknown);
        }
        let listing = Number::new(number);
        self.tables.listings.set_mark(task.id(), listing, Some(mark)).await?;
        let notice = match mark {
            Mark::Liked => "Liked",
            Mark::Disliked => "Disliked",
        };
        let _ = self.chat.answer_press(press, notice).await;
        Ok(Pressed::Marked(task.id(), listing, mark))
    }

    async fn unwatch(&self, press: &PressId, message: MessageId) -> Result<Pressed, PressError> {
        let Some(live) = self.live_messages.find_by_message(message).await? else {
            return Ok(Pressed::Unknown);
        };
        let Some(task) = self.tables.tasks.find(live.task()).await? else {
            return Ok(Pressed::Unknown);
        };
        if task.person() != message.person() {
            return Ok(Pressed::Unknown);
        }
        if task.state() != TaskState::Watching {
            return Ok(Pressed::Unknown);
        }
        let stopped = WatchTask::new(self.tables, self.batches, self.broker)
            .run(
                task.person(),
                task.id(),
                false,
                None,
                None,
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|e| PressError::Task(e.to_string()))?;
        let _ = self.chat.answer_press(press, "Stopped watching").await;
        Ok(Pressed::Unwatched(stopped.id()))
    }

    async fn watch(
        &self,
        press: &PressId,
        message: MessageId,
        now: OffsetDateTime,
    ) -> Result<Pressed, PressError> {
        let task = match self.showings.find(message).await? {
            Some(showing) => self.tables.tasks.find(showing.task()).await?,
            None => match self.live_messages.find_by_message(message).await? {
                Some(live) => self.tables.tasks.find(live.task()).await?,
                None => None,
            },
        };
        let Some(task) = task else {
            return Ok(Pressed::Unknown);
        };
        if task.person() != message.person() {
            return Ok(Pressed::Unknown);
        }
        let watched = WatchTask::new(self.tables, self.batches, self.broker)
            .run(task.person(), task.id(), true, None, None, now)
            .await
            .map_err(|e| PressError::Task(e.to_string()))?;
        let _ = self.chat.answer_press(press, "Watching for new ones").await;
        Ok(Pressed::Watched(watched.id()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PressError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Task(String),
    #[error("{0}")]
    Stop(#[from] crate::tasks::stop_task::StopTaskError),
}
