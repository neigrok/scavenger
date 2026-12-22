use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::people::TelegramId;
use shopper_domain::session::SessionId;
use shopper_domain::task::{Task, TaskId, TaskState};
use time::OffsetDateTime;

use crate::repositories::{Batches, SessionRepository, StoreError, TaskRepository};

#[derive(Debug, thiserror::Error)]
pub enum TellTaskError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error("the words to tell the task are blank")]
    Blank,
    #[error("task {0} was stopped, so it can't be told more")]
    Stopped(TaskId),
    #[error("task {0} failed, so it can't be told more")]
    Failed(TaskId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct TellTask<'a> {
    tasks: &'a dyn TaskRepository,
    sessions: &'a dyn SessionRepository,
    batches: &'a dyn Batches,
}

impl<'a> TellTask<'a> {
    pub fn new(
        tasks: &'a dyn TaskRepository,
        sessions: &'a dyn SessionRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tasks,
            sessions,
            batches,
        }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: TaskId,
        words: &str,
        now: OffsetDateTime,
    ) -> Result<Task, TellTaskError> {
        let words = words.trim();
        if words.is_empty() {
            return Err(TellTaskError::Blank);
        }
        let Some(task) = self.tasks.find(id).await? else {
            return Err(TellTaskError::Unknown(id));
        };
        if task.person() != person {
            return Err(TellTaskError::Unknown(id));
        }
        match task.state() {
            TaskState::Stopped => return Err(TellTaskError::Stopped(id)),
            TaskState::Failed => return Err(TellTaskError::Failed(id)),
            TaskState::Working | TaskState::Waiting | TaskState::Reported | TaskState::Watching => {
            }
        }

        let session_id = SessionId::task(id.uuid());
        let _ = self.sessions.find(session_id).await?;
        let changed = matches!(task.state(), TaskState::Waiting | TaskState::Reported);
        let task = match task.state() {
            TaskState::Waiting | TaskState::Reported => task.with_state(TaskState::Working),
            TaskState::Working | TaskState::Watching | TaskState::Stopped | TaskState::Failed => {
                task
            }
        };
        let mut batch = Batch::new();
        if changed {
            batch.write(Write::ChangedTask(task.clone()));
        }
        batch.write(Write::Notice(NewNotice::new(session_id, words, true, now)));
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("tell a task", &error.to_string()))?;
        Ok(task)
    }
}
