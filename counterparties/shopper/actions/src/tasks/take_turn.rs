use llm::conversation::Message;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::entry::{ClearAt, Entry, EntryNumber, EntryRole};
use shopper_domain::notice::NewNotice;
use shopper_domain::notice::Notice;
use shopper_domain::people::Person;
use shopper_domain::session::{Session, SessionId, SessionState, TurnId};
use shopper_domain::task::{TaskId, TaskState};
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};
use crate::sessions::SessionTables;
use crate::sessions::journal::SessionWriter;

use super::TaskTables;
use super::report::ReportTask;
use super::task_agent::{TaskAgent, TaskTurn, TurnFailure};

const MOST_TOKENS: usize = 100_000;

#[derive(Debug)]
pub enum TaskTurnOutcome {
    Idle,
    Waiting,
    Reported,
    Stopped,
    Failed,
    Retrying,
    Watched,
    Unkept(String),
}

pub struct TakeTaskTurn<'a> {
    sessions: SessionTables<'a>,
    tables: TaskTables<'a>,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
    agent: &'a dyn TaskAgent,
}

impl<'a> TakeTaskTurn<'a> {
    pub fn new(
        sessions: SessionTables<'a>,
        tables: TaskTables<'a>,
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
        agent: &'a dyn TaskAgent,
    ) -> Self {
        Self {
            sessions,
            tables,
            people,
            batches,
            agent,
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
        let session_id = SessionId::task(id.uuid());
        let Some(session) = self.sessions.sessions.find(session_id).await? else {
            return Ok(TaskTurnOutcome::Idle);
        };

        let (session, mut entries, next_number) = match session.state() {
            SessionState::Idle => {
                if matches!(
                    task.state(),
                    TaskState::Stopped | TaskState::Reported | TaskState::Failed
                ) {
                    return Ok(TaskTurnOutcome::Idle);
                }
                let Some(claimed) = self.claim(id, &person, &task, session, now).await? else {
                    return Ok(TaskTurnOutcome::Idle);
                };
                claimed
            }
            SessionState::Working { .. } => {
                if task.state() == TaskState::Stopped {
                    return Ok(TaskTurnOutcome::Stopped);
                }
                let current = self.sessions.entries.chapter(session_id, session.chapter()).await?;
                let next = self.sessions.entries.next_number(session_id).await?;
                (session, current, next)
            }
        };

        let writer = SessionWriter::new(self.batches, session, next_number);
        let mut retried = false;

        loop {
            let Some(current_task) = self.tables.tasks.find(id).await? else {
                return Ok(TaskTurnOutcome::Idle);
            };
            let current_session = writer.session().await;
            let turn = TaskTurn::new(&current_task, &current_session, &entries, now);
            let answered = self.agent.answer(&turn, &writer).await;
            match answered {
                Ok(said) => {
                    let Some(fresh) = self.tables.tasks.find(id).await? else {
                        return Ok(TaskTurnOutcome::Idle);
                    };
                    match fresh.state() {
                        TaskState::Stopped => {
                            self.release(&writer, None).await?;
                            return Ok(TaskTurnOutcome::Stopped);
                        }
                        TaskState::Reported => {
                            self.release(&writer, None).await?;
                            return Ok(TaskTurnOutcome::Reported);
                        }
                        TaskState::Failed => {
                            self.release(&writer, None).await?;
                            return Ok(TaskTurnOutcome::Failed);
                        }
                        TaskState::Watching => {
                            let newest = self
                                .tables
                                .listings
                                .by_task(id)
                                .await?
                                .iter()
                                .map(|l| l.number().value())
                                .max()
                                .unwrap_or(0);
                            let watched = fresh.clone().with_watch_round(newest);
                            self.release(&writer, Some(watched)).await?;
                            return Ok(TaskTurnOutcome::Watched);
                        }
                        TaskState::Working | TaskState::Waiting => {}
                    }

                    let searches = self.tables.searches.by_task(id).await?;
                    let open = searches.iter().any(|search| search.is_open());
                    if open {
                        let waiting = if fresh.state() == TaskState::Waiting {
                            fresh.clone()
                        } else {
                            fresh.clone().with_state(TaskState::Waiting)
                        };
                        if fresh.state() != TaskState::Waiting {
                            self.release(&writer, Some(waiting)).await?;
                        } else {
                            self.release(&writer, None).await?;
                        }
                        return Ok(TaskTurnOutcome::Waiting);
                    }

                    if !retried {
                        retried = true;
                        let owner = self
                            .people
                            .find(fresh.person())
                            .await?
                            .map(|person| person.name().to_owned())
                            .unwrap_or_else(|| "the shopper".to_owned());
                        let harness = format!(
                            "(Not from {owner}: nothing is left open and nothing has been reported. Use report with \
                             what you found, or place another search. If nothing would do, report what was found \
                             and why.)"
                        );
                        let kept = Message::User(harness);
                        if let Err(error) = llm::conversation::Journal::keep(&writer, &kept).await {
                            return Ok(TaskTurnOutcome::Unkept(error.to_string()));
                        }
                        let current_session = writer.session().await;
                        entries = self
                            .sessions
                            .entries
                            .chapter(session_id, current_session.chapter())
                            .await?;
                        continue;
                    }

                    let words = match said.words().trim() {
                        "" => "The task ended without a report.",
                        words => words,
                    };
                    let report =
                        ReportTask::new(self.tables, self.batches).run(id, words, now).await;
                    if let Err(error) = report {
                        return Ok(TaskTurnOutcome::Unkept(error.to_string()));
                    }
                    self.release(&writer, None).await?;
                    return Ok(TaskTurnOutcome::Reported);
                }
                Err(TurnFailure::Model(error)) => {
                    let Some(fresh) = self.tables.tasks.find(id).await? else {
                        return Ok(TaskTurnOutcome::Idle);
                    };
                    if fresh.state() == TaskState::Stopped {
                        self.release(&writer, None).await?;
                        return Ok(TaskTurnOutcome::Stopped);
                    }
                    if fresh.state() == TaskState::Reported {
                        self.release(&writer, None).await?;
                        return Ok(TaskTurnOutcome::Reported);
                    }
                    let tries = fresh.tries() + 1;
                    let owner = self
                        .people
                        .find(fresh.person())
                        .await?
                        .map(|person| person.name().to_owned())
                        .unwrap_or_else(|| "the shopper".to_owned());
                    if tries >= 3 {
                        let failed = fresh.clone().with_tries_and_state(tries, TaskState::Failed);
                        let notice = NewNotice::new(
                            SessionId::chat(fresh.person()),
                            &format!(
                                "(Not from {owner}: the task \"{}\" failed: {error})",
                                fresh.title()
                            ),
                            true,
                            now,
                        );
                        self.release_with_task(&writer, Some(failed), Some(notice)).await?;
                        return Ok(TaskTurnOutcome::Failed);
                    }
                    let retried_task = fresh.clone().with_tries(tries);
                    let notice = NewNotice::new(
                        SessionId::task(id.uuid()),
                        &format!(
                            "(Not from {owner}: the last turn of this task failed: {error}. It tries again.)"
                        ),
                        true,
                        now,
                    );
                    self.release_with_task(&writer, Some(retried_task), Some(notice)).await?;
                    return Ok(TaskTurnOutcome::Retrying);
                }
                Err(TurnFailure::Journal(reason)) => {
                    return Ok(TaskTurnOutcome::Unkept(reason));
                }
            }
        }
    }

    async fn claim(
        &self,
        id: TaskId,
        person: &Person,
        task: &shopper_domain::task::Task,
        session: Session,
        now: OffsetDateTime,
    ) -> Result<Option<(Session, Vec<Entry>, EntryNumber)>, StoreError> {
        let session_id = session.id();
        let notices = self.sessions.notices.untaken(session_id).await?;
        if !notices.iter().any(Notice::wakes) {
            return Ok(None);
        }
        let chapter_entries = self.sessions.entries.chapter(session_id, session.chapter()).await?;
        let next = self.sessions.entries.next_number(session_id).await?;
        let tokens =
            chapter_entries.iter().map(|entry| entry.blocks().chars().count()).sum::<usize>() / 4;
        let rotate = session.edition() != self.agent.edition() || tokens > MOST_TOKENS;
        let turn = TurnId::new(Uuid::new_v4());
        let mut pending = Vec::new();
        let mut number = next;

        let session = if rotate {
            let searches = self.tables.searches.by_task(id).await?;
            let reports = self.tables.reports.by_task(id).await?;
            let recap = self.agent.recap(person, task, &searches, &reports, &chapter_entries);
            pending.push(Entry::new(
                session_id,
                session.chapter() + 1,
                number,
                EntryRole::User,
                &text_blocks(&recap),
            ));
            number = number.next();
            session.with_next_chapter(self.agent.edition())
        } else {
            session
        };
        let chapter = session.chapter();
        let claimed = session
            .claim(turn)
            .map_err(|error| StoreError::new("claim a task session", &error.to_string()))?;
        let said = notices.iter().map(Notice::text).collect::<Vec<_>>().join("\n\n");
        pending.push(Entry::new(
            session_id,
            chapter,
            number,
            EntryRole::User,
            &text_blocks(&said),
        ));
        number = number.next();
        pending.push(
            Entry::new(
                session_id,
                chapter,
                number,
                EntryRole::System,
                &text_blocks(&standing_text(now)),
            )
            .with_clear_at(Some(ClearAt::NextUserMessage)),
        );
        number = number.next();

        let mut batch = Batch::new();
        batch.write(Write::ChangedSession(claimed.clone()));
        for entry in &pending {
            batch.write(Write::Entry(entry.clone()));
        }
        for notice in &notices {
            batch.write(Write::TakenNotice(notice.clone().taken(turn)));
        }
        if task.state() == TaskState::Waiting {
            batch.write(Write::ChangedTask(
                task.clone().with_state(TaskState::Working),
            ));
        }
        match self.batches.commit(&batch).await {
            Ok(()) => {}
            Err(CommitError::OutdatedSession(_) | CommitError::OutdatedTask(_)) => return Ok(None),
            Err(error) => return Err(StoreError::new("claim a task session", &error.to_string())),
        }
        let mut conversation = chapter_entries;
        if rotate {
            conversation = pending;
        } else {
            conversation.extend(pending);
        }
        Ok(Some((claimed, conversation, number)))
    }

    async fn release(
        &self,
        writer: &SessionWriter<'_>,
        task: Option<shopper_domain::task::Task>,
    ) -> Result<(), StoreError> {
        self.release_with_task(writer, task, None).await
    }

    async fn release_with_task(
        &self,
        writer: &SessionWriter<'_>,
        task: Option<shopper_domain::task::Task>,
        notice: Option<NewNotice>,
    ) -> Result<(), StoreError> {
        let session = writer.session().await;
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
        match self.batches.commit(&batch).await {
            Ok(()) => Ok(()),
            Err(error) => Err(StoreError::new(
                "release a task session",
                &error.to_string(),
            )),
        }
    }
}

fn text_blocks(text: &str) -> String {
    serde_json::json!([{ "type": "text", "text": text }]).to_string()
}

fn standing_text(now: OffsetDateTime) -> String {
    let offset = UtcOffset::from_hms(4, 0, 0).unwrap_or(UtcOffset::UTC);
    let dubai = now.to_offset(offset);
    format!(
        "It is {:04}-{:02}-{:02} {:02}:{:02} in Dubai (UTC+4).",
        dubai.year(),
        u8::from(dubai.month()),
        dubai.day(),
        dubai.hour(),
        dubai.minute()
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use llm::conversation::Journal;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::notice::NoticeKind;
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::session::{SessionId, SessionState};
    use shopper_domain::task::{Task, TaskState};
    use shopper_domain::task_report::TaskReport;
    use shopper_domain::task_search::TaskSearch;
    use time::macros::datetime;

    use super::*;
    use crate::agent::Said;
    use crate::repositories::{Batches, SessionRepository, TaskReportRepository, TaskRepository};
    use crate::sessions::SessionTables;
    use crate::tasks::TaskTables;
    use crate::tasks::task_agent::TurnFailure;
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

        fn recap(
            &self,
            _: &Person,
            _: &Task,
            _: &[TaskSearch],
            _: &[TaskReport],
            _: &[Entry],
        ) -> String {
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
        let tables = TaskTables::new(&store, &store, &store, &store, &store);
        let sessions = SessionTables::new(&store, &store, &store, &store);
        let outcome = TakeTaskTurn::new(sessions, tables, &store, &store, &agent)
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
