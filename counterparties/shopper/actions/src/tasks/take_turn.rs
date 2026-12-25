use llm::conversation::{Block, Journal, Message, Reply};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::{NewNotice, Notice};
use shopper_domain::people::Person;
use shopper_domain::session::{Session, SessionId, SessionState};
use shopper_domain::task::{Task, TaskId, TaskState};
use shopper_domain::task_report::ReportBody;
use shopper_domain::task_search::TaskSearch;
use time::OffsetDateTime;

use crate::agent::{AgentError, TurnFailure};
use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};
use crate::sessions::SessionTables;
use crate::sessions::chapter::{Chapter, dubai_time};
use crate::sessions::journal::SessionWriter;

use super::TaskTables;
use super::read_task::ReadTask;
use super::report::{ReportError, ReportTask};
use super::task_agent::{TaskAgent, TaskAgents, TaskTurn};

// how a task stands once its turn is over
#[derive(Debug, PartialEq, Eq)]
pub enum TaskTurnOutcome {
    Idle,
    // something came for it to read while it worked, and its next turn reads it
    Continuing,
    Waiting,
    Reported,
    Watched,
    Retrying,
    Stopped,
    Failed,
    Unkept(String),
}

// takes one turn of a task: claims its session, lets its agent work, and leaves the task waiting, reported, watching or
// given up. A turn cut off by a restart goes on from its transcript
pub struct TakeTaskTurn<'a> {
    sessions: SessionTables<'a>,
    tables: TaskTables<'a>,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
    agents: TaskAgents<'a>,
}

impl<'a> TakeTaskTurn<'a> {
    pub fn new(
        sessions: SessionTables<'a>,
        tables: TaskTables<'a>,
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
        agents: TaskAgents<'a>,
    ) -> Self {
        Self {
            sessions,
            tables,
            people,
            batches,
            agents,
        }
    }

    pub async fn run(
        &self,
        id: TaskId,
        now: OffsetDateTime,
    ) -> Result<TaskTurnOutcome, StoreError> {
        let Some(task) = self.tables.tasks.find(id).await? else {
            return Ok(TaskTurnOutcome::Idle);
        };
        let Some(person) = self.people.find(task.person()).await? else {
            return Ok(TaskTurnOutcome::Idle);
        };
        let Some(session) = self.sessions.sessions.find(SessionId::task(id.uuid())).await? else {
            return Ok(TaskTurnOutcome::Idle);
        };

        let agent = self.agents.working_for(self.tables.bought.buyer(id).await?);
        let chapter = match session.state() {
            SessionState::Idle => {
                let claimed = self.claim(agent, &person, task, session, now).await?;
                let Some(claimed) = claimed else {
                    return Ok(TaskTurnOutcome::Idle);
                };
                claimed
            }
            SessionState::Working { .. } => Chapter::load(self.sessions, session).await?,
        };
        let writer = SessionWriter::new(self.batches, chapter.session().clone(), chapter.next());
        let mut entries = chapter.entries().to_vec();
        let mut is_sent_back = false;

        loop {
            let Some(task) = self.tables.tasks.find(id).await? else {
                return Ok(TaskTurnOutcome::Idle);
            };
            let session = writer.session().await;
            let turn = TaskTurn::new(&task, &session, &entries, now);
            let said = match agent.answer(&turn, &writer).await {
                Ok(said) => said,
                Err(TurnFailure::Model(error)) => {
                    return self.give_up(&writer, &person, id, &error, now).await;
                }
                Err(TurnFailure::Journal(reason)) => return self.unkept(id, reason).await,
            };

            if let Some(outcome) = self.finish(&writer, id).await? {
                return Ok(outcome);
            }

            if !is_sent_back {
                let sent_back = format!(
                    "(Not from {}: nothing is left open and nothing has been reported. Use report with what you \
                     found, or place another search. If nothing would do, report what was found and why.)",
                    person.name()
                );
                if let Err(error) = writer.keep(&Message::User(sent_back)).await {
                    return self.unkept(id, error.to_string()).await;
                }

                entries = self.sessions.entries.chapter(session.id(), session.chapter()).await?;
                is_sent_back = true;
                continue;
            }

            let words = match said.words().trim() {
                "" => "The task ended without a report.",
                words => words,
            };
            let reported = ReportTask::new(self.tables, self.batches)
                .run(id, ReportBody::Words(words.to_owned()), now)
                .await;
            match reported {
                Ok(_) | Err(ReportError::Over(_)) => {}
                Err(ReportError::Store(error)) => return Err(error),
                Err(error @ (ReportError::Unknown(_) | ReportError::Blank)) => {
                    return Ok(TaskTurnOutcome::Unkept(error.to_string()));
                }
            }

            let outcome = self.finish(&writer, id).await?;
            return Ok(outcome.unwrap_or_else(|| {
                TaskTurnOutcome::Unkept("the task went on after its report".to_owned())
            }));
        }
    }

    // claims an idle session with a waking notice: all it was told, and how things stand, open the turn
    async fn claim(
        &self,
        agent: &dyn TaskAgent,
        person: &Person,
        task: Task,
        session: Session,
        now: OffsetDateTime,
    ) -> Result<Option<Chapter>, StoreError> {
        let notices = self.sessions.notices.untaken(session.id()).await?;
        if !notices.iter().any(|notice| notice.wakes_task(task.state())) {
            return Ok(None);
        }
        let Ok(woken) = task.clone().woken() else {
            return Ok(None);
        };

        let chapter = Chapter::load(self.sessions, session).await?;
        let chapter = if chapter.goes_on(agent.edition()) {
            chapter
        } else {
            let Some(reading) = ReadTask::new(self.tables).run(task.id()).await? else {
                return Ok(None);
            };
            let recap = agent.recap(person, &reading, chapter.entries());
            chapter.followed_by(agent.edition(), &recap)?
        };

        let told = notices.iter().map(Notice::text).collect::<Vec<_>>().join("\n\n");
        let due = woken
            .report_by()
            .map(|at| format!("Your report is due by {}.", dubai_time(at)))
            .into_iter()
            .collect::<Vec<_>>();
        let chapter = chapter.with_message(&Message::User(told))?.with_standing(now, &due)?;

        let (claimed, mut batch) = chapter.claimed(&notices)?;
        if woken != task {
            batch.write(Write::ChangedTask(woken));
        }
        match self.batches.commit(&batch).await {
            Ok(()) => Ok(Some(claimed)),
            Err(error) if error.is_outdated() => Ok(None),
            Err(error) => Err(StoreError::new("claim a task session", &error.to_string())),
        }
    }

    // releases the session with the task as it stands now, decided again if the task changed meanwhile. None when a task
    // at work has nothing to wait for: its turn is not over yet
    async fn finish(
        &self,
        writer: &SessionWriter<'_>,
        id: TaskId,
    ) -> Result<Option<TaskTurnOutcome>, StoreError> {
        loop {
            let Some(task) = self.tables.tasks.find(id).await? else {
                return Ok(Some(TaskTurnOutcome::Idle));
            };
            let session = writer.session().await;
            let untaken = self.sessions.notices.untaken(session.id()).await?;
            let searches = self.tables.searches.by_task(id).await?;

            let (task, outcome) = match task.state() {
                TaskState::Stopped => (None, TaskTurnOutcome::Stopped),
                TaskState::Failed => (None, TaskTurnOutcome::Failed),
                TaskState::Reported => (None, TaskTurnOutcome::Reported),
                TaskState::Watching => (Some(task.turned()), TaskTurnOutcome::Watched),
                TaskState::Working | TaskState::Waiting => {
                    if untaken.iter().any(|notice| notice.wakes_task(task.state())) {
                        (Some(task.turned()), TaskTurnOutcome::Continuing)
                    } else if searches.iter().any(TaskSearch::is_open) {
                        (Some(task.waiting()), TaskTurnOutcome::Waiting)
                    } else {
                        return Ok(None);
                    }
                }
            };

            match self.release(session, task, None).await {
                Ok(()) => return Ok(Some(outcome)),
                Err(CommitError::OutdatedTask(_)) => continue,
                Err(error @ CommitError::OutdatedSession(_)) => {
                    return Ok(Some(self.unkept(id, error.to_string()).await?));
                }
                Err(error) => {
                    return Err(StoreError::new(
                        "release a task session",
                        &error.to_string(),
                    ));
                }
            }
        }
    }

    // a turn the model failed: it is tried again, until too many fail one after another and the task is given up
    async fn give_up(
        &self,
        writer: &SessionWriter<'_>,
        person: &Person,
        id: TaskId,
        error: &AgentError,
        now: OffsetDateTime,
    ) -> Result<TaskTurnOutcome, StoreError> {
        let closing = Reply::new(vec![Block::Text(format!(
            "This turn ended early: {error}."
        ))]);
        if let Err(error) = writer.keep(&Message::Model(closing)).await {
            return self.unkept(id, error.to_string()).await;
        }

        loop {
            let Some(task) = self.tables.tasks.find(id).await? else {
                return Ok(TaskTurnOutcome::Idle);
            };
            if task.state().is_ended() {
                let finished = self.finish(writer, id).await?;
                return Ok(finished.unwrap_or(TaskTurnOutcome::Continuing));
            }

            let tried = task.tried();
            let (notice, outcome) = if tried.state().is_over() {
                let told = format!(
                    "(Not from {}: the task \"{}\" was given up after {} failed turns in a row: {error})",
                    person.name(),
                    tried.title(),
                    tried.tries()
                );
                let chat = SessionId::chat(tried.person());
                (
                    NewNotice::new(chat, &told, true, now),
                    TaskTurnOutcome::Failed,
                )
            } else {
                let told = format!(
                    "(Not from {}: your last turn failed: {error}. Go on from where it ended.)",
                    person.name()
                );
                let session = SessionId::task(id.uuid());
                (
                    NewNotice::progress(session, &told, now),
                    TaskTurnOutcome::Retrying,
                )
            };

            match self.release(writer.session().await, Some(tried), Some(notice)).await {
                Ok(()) => return Ok(outcome),
                Err(CommitError::OutdatedTask(_)) => continue,
                Err(error @ CommitError::OutdatedSession(_)) => {
                    return self.unkept(id, error.to_string()).await;
                }
                Err(error) => {
                    return Err(StoreError::new(
                        "release a task session",
                        &error.to_string(),
                    ));
                }
            }
        }
    }

    // a task stopped while its turn ran had its session released with it, so the turn has nowhere to keep its steps
    async fn unkept(&self, id: TaskId, reason: String) -> Result<TaskTurnOutcome, StoreError> {
        let task = self.tables.tasks.find(id).await?;

        match task.map(|task| task.state()) {
            Some(TaskState::Stopped) => Ok(TaskTurnOutcome::Stopped),
            Some(
                TaskState::Working
                | TaskState::Waiting
                | TaskState::Reported
                | TaskState::Watching
                | TaskState::Failed,
            )
            | None => Ok(TaskTurnOutcome::Unkept(reason)),
        }
    }

    async fn release(
        &self,
        session: Session,
        task: Option<Task>,
        notice: Option<NewNotice>,
    ) -> Result<(), CommitError> {
        let released = session
            .finish()
            .map_err(|error| StoreError::new("release a task session", &error.to_string()))?;

        let mut batch = Batch::new();
        batch.write(Write::ChangedSession(released));
        if let Some(task) = task {
            batch.write(Write::ChangedTask(task));
        }
        if let Some(notice) = notice {
            batch.write(Write::Notice(notice));
        }

        self.batches.commit(&batch).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use llm::conversation::Journal;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::entry::Entry;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::notice::NoticeKind;
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::session::{SessionId, SessionState};
    use shopper_domain::task::{Task, TaskState};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::agent::Said;
    use crate::repositories::{Batches, SessionRepository, TaskReportRepository, TaskRepository};
    use crate::sessions::SessionTables;
    use crate::tasks::read_task::TaskReading;
    use crate::testing::FakeErrands;

    struct ScriptedTask {
        replies: Mutex<Vec<String>>,
        seen: Mutex<Vec<usize>>,
    }

    #[async_trait]
    impl TaskAgent for ScriptedTask {
        fn edition(&self) -> &str {
            "task-edition"
        }

        fn recap(&self, _: &Person, _: &TaskReading, _: &[Entry]) -> String {
            "recap".to_owned()
        }

        async fn answer(&self, turn: &TaskTurn<'_>, _: &dyn Journal) -> Result<Said, TurnFailure> {
            self.seen.lock().unwrap().push(turn.entries().len());
            let reply = self.replies.lock().unwrap().remove(0);
            Ok(Said::new(&reply))
        }
    }

    #[tokio::test]
    async fn a_task_with_nothing_open_is_sent_back_once_and_then_its_last_words_are_reported() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            shopper_domain::task::TaskId::new(Uuid::from_u128(9)),
            john.telegram(),
            "A car",
            "Under 80k",
            asked,
        );
        let session = Session::new_task(
            SessionId::task(task.id().uuid()),
            john.telegram(),
            "task-edition",
        );
        let notice = NewNotice::new(
            session.id(),
            "Under 80k",
            true,
            datetime!(2026-12-22 10:00 UTC),
        );
        let mut batch = Batch::new();
        batch.write(Write::NewPerson(john.clone()));
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSession(session));
        batch.write(Write::Notice(notice));
        store.commit(&batch).await.unwrap();

        let agent = ScriptedTask {
            replies: Mutex::new(vec![
                "Nothing yet.".to_owned(),
                "No car would do.".to_owned(),
            ]),
            seen: Mutex::new(Vec::new()),
        };
        let tables = store.tables();
        let sessions = SessionTables::new(&store, &store, &store, &store);
        let outcome = TakeTaskTurn::new(
            sessions,
            tables,
            &store,
            &store,
            TaskAgents::new(&agent, &agent),
        )
        .run(task.id(), datetime!(2026-12-22 10:00 UTC))
        .await
        .unwrap();

        assert!(matches!(outcome, TaskTurnOutcome::Reported));
        assert_eq!(agent.seen.lock().unwrap().len(), 2);
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Reported);
        let reports = TaskReportRepository::by_task(&store, task.id()).await.unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].body().words(), Some("No car would do."));
        let notices = store.notices().await;
        let report_notice =
            notices.iter().find(|notice| notice.kind() == NoticeKind::TaskReport).unwrap();
        assert_eq!(report_notice.session(), SessionId::chat(john.telegram()));
        let session = SessionRepository::find(&store, SessionId::task(task.id().uuid()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(session.state(), SessionState::Idle);
        let entries = store.entries().await;
        assert!(entries.iter().any(|entry| entry.blocks().contains("nothing is left open")));
    }
}
