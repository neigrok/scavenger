use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::TelegramId;
use shopper_domain::session::{SessionId, SessionState};
use shopper_domain::task::{Task, TaskId, TaskState};

use crate::repositories::{
    Batches, SessionRepository, StoreError, TaskRepository, WatchScheduleRepository,
};

#[derive(Debug, thiserror::Error)]
pub enum StopTaskError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct StopTask<'a> {
    tasks: &'a dyn TaskRepository,
    sessions: &'a dyn SessionRepository,
    watches: &'a dyn WatchScheduleRepository,
    batches: &'a dyn Batches,
}

impl<'a> StopTask<'a> {
    pub fn new(
        tasks: &'a dyn TaskRepository,
        sessions: &'a dyn SessionRepository,
        watches: &'a dyn WatchScheduleRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tasks,
            sessions,
            watches,
            batches,
        }
    }

    pub async fn run(&self, person: TelegramId, id: TaskId) -> Result<Task, StopTaskError> {
        let Some(task) = self.tasks.find(id).await? else {
            return Err(StopTaskError::Unknown(id));
        };
        if task.person() != person {
            return Err(StopTaskError::Unknown(id));
        }
        if task.state() == TaskState::Stopped {
            return Ok(task);
        }

        let stopped = task.with_state(TaskState::Stopped);
        let watches = self.watches.by_task(id).await?;
        let ending = watches
            .into_iter()
            .filter(|watch| watch.state().is_active())
            .map(|watch| watch.ending())
            .collect::<Vec<_>>();
        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(stopped.clone()));
        for watch in &ending {
            batch.write(Write::ChangedWatch(watch.clone()));
        }

        let session_id = SessionId::task(id.uuid());
        if let Some(session) = self.sessions.find(session_id).await? {
            let released = match session.state() {
                SessionState::Working { .. } => session.finish().ok(),
                SessionState::Idle => None,
            };
            if let Some(released) = released {
                batch.write(Write::ChangedSession(released));
            }
        }

        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("stop a task", &error.to_string()))?;
        Ok(stopped)
    }
}
