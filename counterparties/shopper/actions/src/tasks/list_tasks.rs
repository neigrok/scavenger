use shopper_domain::people::TelegramId;
use shopper_domain::task::Task;

use crate::repositories::{StoreError, TaskRepository};

pub struct ListTasks<'a> {
    tasks: &'a dyn TaskRepository,
}

impl<'a> ListTasks<'a> {
    pub fn new(tasks: &'a dyn TaskRepository) -> Self {
        Self { tasks }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        include_ended: bool,
    ) -> Result<Vec<Task>, StoreError> {
        self.tasks.of_person(person, include_ended).await
    }
}
