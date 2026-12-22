use shopper_domain::task::{Task, TaskLiveMessage};
use tracing::warn;

use crate::chat::{Chat, ChatError, TaskLive};
use crate::repositories::{
    ListingRepository, StoreError, TaskLiveMessageRepository, TaskRepository, TaskSearchRepository,
};

#[derive(Debug, thiserror::Error)]
pub enum PaintError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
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

    // one task's message that can't be drawn holds up no other: it is drawn at the next painting
    pub async fn run(&self) -> Result<usize, PaintError> {
        let mut painted = 0;

        for task in self.tasks.open_all().await? {
            match self.paint(&task).await {
                Ok(()) => painted += 1,
                Err(PaintError::Chat(error @ ChatError::Flooded { .. })) => {
                    return Err(error.into());
                }
                Err(PaintError::Chat(error)) => {
                    warn!(task = %task.id(), %error, "a task's live message isn't drawn");
                }
                Err(error @ PaintError::Store(_)) => return Err(error),
            }
        }

        for message in self.live_messages.unsettled().await? {
            let task = self.tasks.find(message.task()).await?;
            if task.as_ref().is_some_and(|task| !task.state().is_ended()) {
                continue;
            }

            if let Some(task) = task {
                let live = self.view(task).await?;
                match self.chat.redraw_task_live(&message, &live).await {
                    Ok(()) => painted += 1,
                    Err(error @ ChatError::Refused { .. }) => {
                        warn!(task = %message.task(), %error, "an ended task's live message stays as it was");
                    }
                    Err(error @ ChatError::Unavailable { .. }) => {
                        warn!(task = %message.task(), %error, "an ended task's live message isn't drawn");
                        continue;
                    }
                    Err(error @ ChatError::Flooded { .. }) => return Err(error.into()),
                }
            }
            self.live_messages.settle(message.task()).await?;
        }

        Ok(painted)
    }

    // kept anew each time, so a message settled at a report is drawn on once its task goes on
    async fn paint(&self, task: &Task) -> Result<(), PaintError> {
        let live = self.view(task.clone()).await?;

        let message = match self.live_messages.by_task(task.id()).await? {
            Some(message) => {
                self.chat.redraw_task_live(&message, &live).await?;
                message
            }
            None => {
                let said = self.chat.show_task_live(task.person(), task.asked(), &live).await?;
                TaskLiveMessage::new(task.id(), said)
            }
        };

        Ok(self.live_messages.put(&message).await?)
    }

    async fn view(&self, task: Task) -> Result<TaskLive, StoreError> {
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
