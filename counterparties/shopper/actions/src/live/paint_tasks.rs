use std::collections::HashMap;

use shopper_domain::task::{Task, TaskId, TaskLiveMessage};
use tokio::sync::Mutex;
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
    // what each open task's message shows by now
    drawn: Mutex<HashMap<TaskId, TaskLive>>,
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
            drawn: Mutex::new(HashMap::new()),
        }
    }

    // one task's message that can't be drawn holds up no other: it is drawn at the next painting
    pub async fn run(&self) -> Result<usize, PaintError> {
        let mut painted = 0;

        for task in self.tasks.open_all().await? {
            match self.paint(&task).await {
                Ok(true) => painted += 1,
                Ok(false) => {}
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
            self.drawn.lock().await.remove(&message.task());
        }

        Ok(painted)
    }

    // drawn only when there is something else to show: Telegram shuts out a bot that redraws all the time, and its people's
    // answers with it. Kept anew each time, so a message settled at a report is drawn on once its task goes on
    async fn paint(&self, task: &Task) -> Result<bool, PaintError> {
        let live = self.view(task.clone()).await?;
        if self.drawn.lock().await.get(&task.id()) == Some(&live) {
            return Ok(false);
        }

        let message = match self.live_messages.by_task(task.id()).await? {
            Some(message) => {
                match self.chat.redraw_task_live(&message, &live).await {
                    Ok(()) => {}
                    Err(error @ ChatError::Refused { .. }) => {
                        warn!(task = %task.id(), %error, "a task's live message stays as it was");
                    }
                    Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                        return Err(error.into());
                    }
                }
                message
            }
            None => {
                let said = self.chat.show_task_live(task.person(), task.asked(), &live).await?;
                TaskLiveMessage::new(task.id(), said)
            }
        };

        self.live_messages.put(&message).await?;
        self.drawn.lock().await.insert(task.id(), live);

        Ok(true)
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

#[cfg(test)]
mod tests {
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use uuid::Uuid;

    use super::*;
    use crate::repositories::Batches;
    use crate::testing::{FakeChat, FakeErrands};

    #[tokio::test]
    async fn a_live_message_is_drawn_again_only_once_there_is_something_else_to_show() {
        let store = FakeErrands::new();
        let chat = FakeChat::new();
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(4));
        let id = TaskId::new(Uuid::from_u128(1));
        let task = Task::new(id, john, "A sofa", "Grey", asked);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        store.commit(&batch).await.unwrap();

        let paint = PaintTasks::new(&store, &store, &store, &store, &chat);
        let shown = [paint.run().await.unwrap(), paint.run().await.unwrap()];
        assert_eq!(shown, [1, 0]);

        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(task.waiting()));
        store.commit(&batch).await.unwrap();
        let flooded = ChatError::Flooded {
            doing: "redraw how a task goes".to_owned(),
            wait: std::time::Duration::from_secs(5),
        };
        chat.fail_next(flooded).await;
        let blocked = paint.run().await.is_err();
        let redrawn = [paint.run().await.unwrap(), paint.run().await.unwrap()];

        assert!(blocked);
        assert_eq!(redrawn, [1, 0]);
        assert_eq!(chat.done().await.len(), 2);
    }
}
