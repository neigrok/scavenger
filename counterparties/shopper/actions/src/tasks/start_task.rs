use shopper_domain::batch::{Batch, Write};
use shopper_domain::message::MessageId;
use shopper_domain::notice::NewNotice;
use shopper_domain::people::Person;
use shopper_domain::session::{Session, SessionId};
use shopper_domain::task::Task;
use time::OffsetDateTime;

use crate::repositories::{Batches, StoreError, TaskRepository};

#[derive(Debug, thiserror::Error)]
pub enum StartTaskError {
    #[error("a task needs a title")]
    BlankTitle,
    #[error("a task needs a brief")]
    BlankBrief,
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug)]
pub enum Started {
    New(Task),
    Before(Task),
}

pub struct StartTask<'a> {
    tasks: &'a dyn TaskRepository,
    batches: &'a dyn Batches,
    edition: String,
}

impl<'a> StartTask<'a> {
    pub fn new(tasks: &'a dyn TaskRepository, batches: &'a dyn Batches, edition: &str) -> Self {
        Self {
            tasks,
            batches,
            edition: edition.to_owned(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run(
        &self,
        chat: SessionId,
        call_id: &str,
        person: &Person,
        asked: MessageId,
        title: &str,
        brief: &str,
        now: OffsetDateTime,
    ) -> Result<Started, StartTaskError> {
        let title = title.trim();
        let brief = brief.trim();
        if title.is_empty() {
            return Err(StartTaskError::BlankTitle);
        }
        if brief.is_empty() {
            return Err(StartTaskError::BlankBrief);
        }

        let id = super::task_id(chat, call_id);
        if let Some(before) = self.tasks.find(id).await? {
            return Ok(Started::Before(before));
        }

        let task = Task::new(id, person.telegram(), title, brief, asked).asked_at(now);
        let session =
            Session::new_task(SessionId::task(id.uuid()), person.telegram(), &self.edition);
        let notice = NewNotice::new(session.id(), brief, true, now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSession(session));
        batch.write(Write::Notice(notice));
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("start a task", &error.to_string()))?;
        Ok(Started::New(task))
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::notice::NoticeKind;
    use shopper_domain::people::TelegramId;
    use shopper_domain::session::SessionId;
    use shopper_domain::task::TaskState;
    use time::macros::datetime;

    use super::*;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn starting_a_task_makes_its_session_and_brief_notice_once_for_the_same_call() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let now = datetime!(2026-12-22 10:00 UTC);
        let start = StartTask::new(&store, &store, "edition");
        let chat = SessionId::chat(john.telegram());

        let first = start
            .run(
                chat,
                "call-1",
                &john,
                asked,
                " A family car ",
                " Under 80k ",
                now,
            )
            .await
            .unwrap();
        let again = start
            .run(
                chat,
                "call-1",
                &john,
                asked,
                "A family car",
                "Under 80k",
                now,
            )
            .await
            .unwrap();

        let task = match (first, again) {
            (Started::New(task), Started::Before(before)) => {
                assert_eq!(task.id(), before.id());
                task
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(
            (task.title(), task.brief(), task.state()),
            ("A family car", "Under 80k", TaskState::Working)
        );
        let notices = store.notices().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind(), NoticeKind::Words);
        assert_eq!(notices[0].text(), "Under 80k");
        assert_eq!(notices[0].session(), SessionId::task(task.id().uuid()));
        assert_eq!(
            crate::repositories::SessionRepository::find(&store, SessionId::task(task.id().uuid()))
                .await
                .unwrap()
                .unwrap()
                .edition(),
            "edition"
        );
        assert_eq!(store.tasks().await.len(), 1);
    }
}
