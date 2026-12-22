use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::TelegramId;
use shopper_domain::session::{Session, SessionId};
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
        loop {
            let task = self.tasks.find(id).await?.filter(|task| task.person() == person);
            let Some(task) = task else {
                return Err(StopTaskError::Unknown(id));
            };
            if task.state() == TaskState::Stopped {
                return Ok(task);
            }
            let watches = self.watches.by_task(id).await?;
            let session = self.sessions.find(SessionId::task(id.uuid())).await?;

            let stopped = task.stopped();
            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(stopped.clone()));
            for watch in watches.into_iter().filter(|watch| watch.state().is_active()) {
                batch.write(Write::ChangedWatch(watch.ending()));
            }
            // a turn under way can keep no more steps, and ends
            if let Some(Ok(released)) = session.map(Session::finish) {
                batch.write(Write::ChangedSession(released));
            }

            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(stopped),
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("stop a task", &error.to_string()).into());
                }
            }
        }
    }
}
