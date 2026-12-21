use shopper_domain::batch::{Batch, Write};
use shopper_domain::task::{Plan, Task, TaskId, TaskState};

use crate::repositories::{Batches, CommitError, StoreError, TaskRepository};

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("this task doesn't exist")]
    Unknown(TaskId),
    #[error("the task was stopped or failed")]
    Ended,
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct PlanTask<'a> {
    tasks: &'a dyn TaskRepository,
    batches: &'a dyn Batches,
}

impl<'a> PlanTask<'a> {
    pub fn new(tasks: &'a dyn TaskRepository, batches: &'a dyn Batches) -> Self {
        Self { tasks, batches }
    }

    pub async fn run(&self, id: TaskId, plan: Plan) -> Result<Task, PlanError> {
        loop {
            let Some(task) = self.tasks.find(id).await? else {
                return Err(PlanError::Unknown(id));
            };
            if matches!(task.state(), TaskState::Stopped | TaskState::Failed) {
                return Err(PlanError::Ended);
            }
            let planned = task.with_plan(plan.clone());
            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(planned.clone()));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(planned),
                Err(CommitError::OutdatedTask(_)) => continue,
                Err(error) => {
                    return Err(StoreError::new("set a task's plan", &error.to_string()).into());
                }
            }
        }
    }
}
