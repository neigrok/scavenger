use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::session::SessionId;
use shopper_domain::task::{TaskId, TaskState};
use shopper_domain::task_report::{ReportBody, TaskReport};
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, StoreError};
use crate::tasks::TaskTables;
use crate::tasks::read_task::TaskReading;

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("this task doesn't exist")]
    Unknown(TaskId),
    #[error("the report is blank")]
    Blank,
    #[error("task {id} is {state}, so it can't report")]
    Ended { id: TaskId, state: &'static str },
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct ReportTask<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> ReportTask<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches) -> Self {
        Self { tables, batches }
    }

    pub async fn run(
        &self,
        id: TaskId,
        words: &str,
        now: OffsetDateTime,
    ) -> Result<TaskReport, ReportError> {
        let words = words.trim();
        if words.is_empty() {
            return Err(ReportError::Blank);
        }

        loop {
            let Some(task) = self.tables.tasks.find(id).await? else {
                return Err(ReportError::Unknown(id));
            };
            match task.state() {
                TaskState::Stopped => {
                    return Err(ReportError::Ended {
                        id,
                        state: "stopped",
                    });
                }
                TaskState::Failed => {
                    return Err(ReportError::Ended {
                        id,
                        state: "failed",
                    });
                }
                TaskState::Working
                | TaskState::Waiting
                | TaskState::Reported
                | TaskState::Watching => {}
            }
            let number = self.tables.reports.next_number(id).await?;
            let report = TaskReport::new(id, number, ReportBody::Words(words.to_owned()));
            let mut reports = self.tables.reports.by_task(id).await?;
            reports.push(report.clone());
            let searches = self.tables.searches.by_task(id).await?;
            let listings = self.tables.listings.by_task(id).await?;
            let watches = self.tables.schedules.by_task(id).await?;
            let watching = task.watch_cadence().is_some()
                && watches.iter().any(|watch| watch.state().is_active());
            let reported = match task.state() {
                TaskState::Watching => task.clone().with_state(TaskState::Watching),
                TaskState::Working | TaskState::Waiting | TaskState::Reported if watching => {
                    let from = listings.iter().map(|l| l.number().value()).max().unwrap_or(0);
                    task.clone().watching(from)
                }
                TaskState::Working | TaskState::Waiting | TaskState::Reported => {
                    if task.watch_cadence().is_some() {
                        task.clone().reported_without_watch()
                    } else {
                        task.clone().with_state(TaskState::Reported)
                    }
                }
                TaskState::Stopped | TaskState::Failed => {
                    return Err(ReportError::Ended {
                        id,
                        state: task.state().name(),
                    });
                }
            };
            let reading = TaskReading {
                task: reported.clone(),
                searches,
                reports,
                listings,
                watches: watches.clone(),
            };
            let notice =
                NewNotice::task_report(SessionId::chat(task.person()), id, &reading.words(), now);
            let mut batch = Batch::new();
            batch.write(Write::TaskReport(report.clone()));
            batch.write(Write::ChangedTask(reported));
            batch.write(Write::Notice(notice));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(report),
                Err(CommitError::OutdatedTask(_)) => continue,
                Err(error) => {
                    return Err(StoreError::new("report a task", &error.to_string()).into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::notice::NoticeKind;
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::session::SessionId;
    use shopper_domain::task::{Task, TaskId, TaskState};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::repositories::Batches;
    use crate::tasks::TaskTables;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn a_report_is_kept_marks_the_task_reported_and_wakes_the_chat_agent_to_read_it() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A family car",
            "Under 80k AED",
            asked,
        );
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        store.commit(&batch).await.unwrap();
        let tables = TaskTables::new(&store, &store, &store, &store, &store);
        let now = datetime!(2026-12-22 10:00 UTC);

        ReportTask::new(tables, &store).run(task.id(), "A 2019 Camry for 60k.", now).await.unwrap();

        let kept =
            crate::repositories::TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Reported);
        let reports =
            crate::repositories::TaskReportRepository::by_task(&store, task.id()).await.unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].body().words(), Some("A 2019 Camry for 60k."));
        let notices = store.notices().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind(), NoticeKind::TaskReport);
        assert_eq!(notices[0].task(), Some(task.id()));
        assert_eq!(notices[0].session(), SessionId::chat(john.telegram()));
        assert!(notices[0].text().contains("A 2019 Camry for 60k."));
    }
}
