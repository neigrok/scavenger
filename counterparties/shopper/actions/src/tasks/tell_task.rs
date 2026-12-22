use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::people::TelegramId;
use shopper_domain::session::SessionId;
use shopper_domain::task::{Task, TaskId, TaskOver};
use time::OffsetDateTime;

use crate::repositories::{Batches, StoreError, TaskRepository};

#[derive(Debug, thiserror::Error)]
pub enum TellTaskError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error("the words to tell the task are blank")]
    Blank,
    #[error(transparent)]
    Over(#[from] TaskOver),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// tells a task more of what its person wants, and it goes on from there, whether it had reported or not
pub struct TellTask<'a> {
    tasks: &'a dyn TaskRepository,
    batches: &'a dyn Batches,
}

impl<'a> TellTask<'a> {
    pub fn new(tasks: &'a dyn TaskRepository, batches: &'a dyn Batches) -> Self {
        Self { tasks, batches }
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

        loop {
            let task = self.tasks.find(id).await?.filter(|task| task.person() == person);
            let Some(task) = task else {
                return Err(TellTaskError::Unknown(id));
            };
            let told = task.told(now)?;

            let notice = NewNotice::new(SessionId::task(id.uuid()), words, true, now);
            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(told.clone()));
            batch.write(Write::Notice(notice));

            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(told),
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("tell a task", &error.to_string()).into());
                }
            }
        }
    }
}
