use std::collections::HashMap;

use shopper_domain::task::{Task, TaskId};

use crate::repositories::{StoreError, TaskRepository};

// tasks that are due, the person with the fewest open tasks first
pub struct DueTasks<'a> {
    tasks: &'a dyn TaskRepository,
}

impl<'a> DueTasks<'a> {
    pub fn new(tasks: &'a dyn TaskRepository) -> Self {
        Self { tasks }
    }

    pub async fn run(&self) -> Result<Vec<TaskId>, StoreError> {
        let working = self.tasks.working().await?;
        let mut counts: HashMap<_, usize> = HashMap::new();
        for task in &working {
            let count = self.tasks.open_count(task.person()).await?;
            counts.insert(task.person(), count);
        }
        let mut working: Vec<Task> = working;
        working.sort_by_key(|task| (counts.get(&task.person()).copied().unwrap_or(0), task.id()));
        Ok(working.into_iter().map(|task| task.id()).collect())
    }
}
