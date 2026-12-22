use shopper_domain::task::{TaskLiveMessage, TaskState};

use crate::chat::{Chat, TaskLive};
use crate::repositories::{
    ListingRepository, StoreError, TaskLiveMessageRepository, TaskRepository, TaskSearchRepository,
};

#[derive(Debug, thiserror::Error)]
pub enum PaintError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] crate::chat::ChatError),
}

pub struct PaintTasks<'a> {
    tasks: &'a dyn TaskRepository,
    searches: &'a dyn TaskSearchRepository,
    listings: &'a dyn ListingRepository,
    live_messages: &'a dyn TaskLiveMessageRepository,
    chat: &'a dyn Chat,
}

impl<'a> PaintTasks<'a> {
    pub fn new(
        tasks: &'a dyn TaskRepository,
        searches: &'a dyn TaskSearchRepository,
        listings: &'a dyn ListingRepository,
        live_messages: &'a dyn TaskLiveMessageRepository,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            tasks,
            searches,
            listings,
            live_messages,
            chat,
        }
    }

    pub async fn run(&self) -> Result<usize, PaintError> {
        let mut painted = 0;
        for task in self.tasks.open_all().await? {
            let live = self.view(task.id()).await?;
            match self.live_messages.by_task(task.id()).await? {
                Some(message) => {
                    self.chat.redraw_task_live(&message, &live).await?;
                    if task.state() == TaskState::Watching {
                        self.live_messages.put(&message).await?;
                    }
                }
                None => {
                    let said = self.chat.show_task_live(task.person(), task.asked(), &live).await?;
                    self.live_messages.put(&TaskLiveMessage::new(task.id(), said)).await?;
                }
            }
            painted += 1;
        }

        for message in self.live_messages.unsettled().await? {
            let Some(task) = self.tasks.find(message.task()).await? else {
                self.live_messages.settle(message.task()).await?;
                continue;
            };
            if !matches!(
                task.state(),
                TaskState::Stopped | TaskState::Failed | TaskState::Reported
            ) {
                continue;
            }
            let live = self.view(task.id()).await?;
            self.chat.redraw_task_live(&message, &live).await?;
            self.live_messages.settle(task.id()).await?;
            painted += 1;
        }

        Ok(painted)
    }

    async fn view(&self, task: shopper_domain::task::TaskId) -> Result<TaskLive, StoreError> {
        let Some(task) = self.tasks.find(task).await? else {
            return Err(StoreError::new("draw a task", "the task is gone"));
        };
        let searches = self.searches.by_task(task.id()).await?;
        let mut counts = Vec::new();
        for search in &searches {
            for (counterparty, count) in self.listings.count_by_order(search.order()).await? {
                counts.push((search.order(), counterparty, count));
            }
        }
        Ok(TaskLive {
            task,
            searches,
            counts,
        })
    }
}
