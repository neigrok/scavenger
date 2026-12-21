use shopper_domain::message::MessageId;
use shopper_domain::task::{TaskId, TaskState};

use crate::chat::{Button, Chat, PressId};
use crate::repositories::{
    Batches, SessionRepository, StoreError, TaskLiveMessageRepository, TaskRepository,
};
use crate::tasks::stop_task::StopTask;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Stopped(TaskId),
    AlreadyStopped(TaskId),
    Unknown,
}

pub struct PressButton<'a> {
    tasks: &'a dyn TaskRepository,
    sessions: &'a dyn SessionRepository,
    live_messages: &'a dyn TaskLiveMessageRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn Chat,
}

impl<'a> PressButton<'a> {
    pub fn new(
        tasks: &'a dyn TaskRepository,
        sessions: &'a dyn SessionRepository,
        live_messages: &'a dyn TaskLiveMessageRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            tasks,
            sessions,
            live_messages,
            batches,
            chat,
        }
    }

    pub async fn run(
        &self,
        press: &PressId,
        message: MessageId,
        button: Button,
    ) -> Result<Pressed, PressError> {
        match button {
            Button::Stop => self.stop(press, message).await,
            Button::Watch | Button::Unwatch | Button::Mark { .. } => Ok(Pressed::Unknown),
        }
    }

    async fn stop(&self, press: &PressId, message: MessageId) -> Result<Pressed, PressError> {
        let Some(live) = self.live_messages.find_by_message(message).await? else {
            return Ok(Pressed::Unknown);
        };
        let Some(task) = self.tasks.find(live.task()).await? else {
            return Ok(Pressed::Unknown);
        };
        if task.person() != message.person() {
            return Ok(Pressed::Unknown);
        }
        if task.state() == TaskState::Stopped {
            let _ = self.chat.answer_press(press, "Already stopped").await;
            return Ok(Pressed::AlreadyStopped(task.id()));
        }
        let stopped = StopTask::new(self.tasks, self.sessions, self.batches)
            .run(task.person(), task.id())
            .await?;
        let _ = self.chat.answer_press(press, "Stopped").await;
        Ok(Pressed::Stopped(stopped.id()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PressError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Stop(#[from] crate::tasks::stop_task::StopTaskError),
}
