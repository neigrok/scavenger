use std::collections::HashMap;

use shopper_domain::task::TaskId;

use crate::repositories::{StoreError, TaskRepository};

// tasks with something to read, or cut off in the middle of a turn: the person with the fewest open tasks first
pub struct DueTasks<'a> {
    tasks: &'a dyn TaskRepository,
}

impl<'a> DueTasks<'a> {
    pub fn new(tasks: &'a dyn TaskRepository) -> Self {
        Self { tasks }
    }

    pub async fn run(&self) -> Result<Vec<TaskId>, StoreError> {
        let mut due = self.tasks.due().await?;
        let mut counts: HashMap<_, usize> = HashMap::new();
        for task in &due {
            let count = self.tasks.open_count(task.person()).await?;
            counts.insert(task.person(), count);
        }
        due.sort_by_key(|task| (counts.get(&task.person()).copied().unwrap_or(0), task.id()));
        Ok(due.into_iter().map(|task| task.id()).collect())
    }
}
