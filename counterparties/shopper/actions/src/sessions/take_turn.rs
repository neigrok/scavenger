use llm::conversation::{Block, Journal, Message, Reply, ToolOutcome};
use serde_json::json;
use serde_json::value::RawValue;
use shopper_domain::answer::Answer;
use shopper_domain::message::MessageId;
use shopper_domain::notice::{Notice, NoticeKind};
use shopper_domain::people::Person;
use shopper_domain::session::{Session, SessionId, SessionState};
use shopper_domain::task::Task;
use shopper_domain::transcript::Transcript;
use time::OffsetDateTime;

use crate::agent::{AgentError, TurnFailure};
use crate::repositories::{AnswerRepository, Batches, MessageRepository, StoreError};
use crate::tasks::TaskTables;

use super::SessionTables;
use super::chapter::Chapter;
use super::chat_agent::{ChatAgent, ChatTurn};
use super::journal::SessionWriter;
use super::release_sessions::ReleaseSessions;

#[derive(Debug)]
pub enum Turn {
    Idle,
    Answered(Answer),
    Excused(Answer, AgentError),
    Unkept(String),
}

pub struct TakeTurn<'a> {
    tables: SessionTables<'a>,
    messages: &'a dyn MessageRepository,
    answers: &'a dyn AnswerRepository,
    batches: &'a dyn Batches,
    agent: &'a dyn ChatAgent,
    tasks: TaskTables<'a>,
}

impl<'a> TakeTurn<'a> {
    pub fn new(
        tables: SessionTables<'a>,
        tasks: TaskTables<'a>,
        messages: &'a dyn MessageRepository,
        answers: &'a dyn AnswerRepository,
        batches: &'a dyn Batches,
        agent: &'a dyn ChatAgent,
    ) -> Self {
        Self {
            tables,
            tasks,
            messages,
            answers,
            batches,
            agent,
        }
    }

    pub async fn run(&self, person: &Person, now: OffsetDateTime) -> Result<Turn, StoreError> {
        let id = SessionId::chat(person.telegram());
        let Some(session) = self.tables.sessions.find(id).await? else {
            return Ok(Turn::Idle);
        };
        let answering = self.waiting_message(person).await?;
        let Some(answering) = answering else {
            return Ok(Turn::Unkept("no message waited for the answer".to_owned()));
        };

        let chapter = match session.state() {
            SessionState::Idle => {
                let Some(claimed) = self.claim(person, session, now).await? else {
                    return Ok(Turn::Idle);
                };
                claimed
            }
            SessionState::Working { .. } => Chapter::load(self.tables, session).await?,
        };

        let writer = SessionWriter::new(self.batches, chapter.session().clone(), chapter.next());
        let turn = ChatTurn::new(person, chapter.session(), chapter.entries(), now, answering);
        let said = self.agent.answer(&turn, &writer).await;
        let release = ReleaseSessions::new(self.batches);

        match said {
            Ok(said) => {
                let answer = Answer::new(answering, said.words())
                    .with_reaction(said.reaction())
                    .with_showings(said.showings().to_vec());
                let Some(_) = release.run(writer.session().await, Some(&answer)).await? else {
                    return Ok(Turn::Unkept(
                        "the session was changed by someone else".to_owned(),
                    ));
                };

                Ok(Turn::Answered(answer))
            }
            Err(TurnFailure::Model(error)) => {
                let excuse =
                    "Sorry, I can't answer just now. Please write again in a little while.";

                // the transcript holds what the person was told, so the next turn goes on from it
                let told = Message::Model(Reply::new(vec![Block::Text(excuse.to_owned())]));
                if let Err(error) = writer.keep(&told).await {
                    return Ok(Turn::Unkept(error.to_string()));
                }

                let answer = Answer::new(answering, excuse);
                let Some(_) = release.run(writer.session().await, Some(&answer)).await? else {
                    return Ok(Turn::Unkept(
                        "the session was changed by someone else".to_owned(),
                    ));
                };

                Ok(Turn::Excused(answer, error))
            }
            Err(TurnFailure::Journal(reason)) => Ok(Turn::Unkept(reason)),
        }
    }

    // claims an idle session with a waking notice: the notices and how things stand are appended as the turn's first
    // entries, in one transaction over the session's version
    async fn claim(
        &self,
        person: &Person,
        session: Session,
        now: OffsetDateTime,
    ) -> Result<Option<Chapter>, StoreError> {
        let notices = self.tables.notices.untaken(session.id()).await?;
        if !notices.iter().any(Notice::wakes) {
            return Ok(None);
        }

        let chapter = Chapter::load(self.tables, session).await?;
        let chapter = if chapter.goes_on(self.agent.edition()) {
            chapter
        } else {
            let facts = self.tables.facts.facts(person.telegram()).await?;
            let tasks = self.tasks.tasks.of_person(person.telegram(), true).await?;
            let recap = self.agent.recap(person, &facts, &tasks, chapter.entries());
            chapter.followed_by(self.agent.edition(), &recap)?
        };

        let words = notices
            .iter()
            .filter(|notice| notice.kind() == NoticeKind::Words)
            .map(Notice::text)
            .collect::<Vec<_>>();
        let said = match words.as_slice() {
            [] => format!("(Not from {}: a task reported.)", person.name()),
            words => words.join("\n\n"),
        };
        let mut chapter = chapter.with_message(&Message::User(said))?;

        for notice in &notices {
            let (NoticeKind::TaskReport, Some(task)) = (notice.kind(), notice.task()) else {
                continue;
            };
            let input = RawValue::from_string(json!({ "task": task.to_string() }).to_string())
                .map_err(|error| StoreError::new("write a read_task call", &error.to_string()))?;
            let (calling, answer) = Message::written_call(
                &format!("report-{}", notice.id().value()),
                "read_task",
                input,
                ToolOutcome::Done(notice.text().to_owned()),
            );
            chapter = chapter.with_message(&calling)?.with_message(&answer)?;
        }

        let open = self.tasks.tasks.open(person.telegram()).await?;
        let lines = match open.as_slice() {
            [] => vec!["No tasks are open for them.".to_owned()],
            tasks => ["Their open tasks:".to_owned()]
                .into_iter()
                .chain(tasks.iter().map(Task::line))
                .collect(),
        };
        let chapter = chapter.with_standing(now, &lines)?;

        let (claimed, batch) = chapter.claimed(&notices)?;
        match self.batches.commit(&batch).await {
            Ok(()) => Ok(Some(claimed)),
            Err(error) if error.is_outdated() => Ok(None),
            Err(error) => Err(StoreError::new("claim a session", &error.to_string())),
        }
    }

    async fn waiting_message(&self, person: &Person) -> Result<Option<MessageId>, StoreError> {
        let messages = self.messages.recent(person.telegram(), Transcript::SHOWN).await?;
        let latest = messages.last().map(|message| message.id());
        let answers = self.answers.recent(person.telegram(), Transcript::SHOWN).await?;
        let transcript = Transcript::new(messages, answers);

        Ok(transcript.waiting().last().map(|message| message.id()).or(latest))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use llm::conversation::{Block, Journal, Message, Reply};
    use shopper_domain::answer::Reaction;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::entry::{ClearAt, Entry, EntryNumber, EntryRole};
    use shopper_domain::memory::Fact;
    use shopper_domain::message::{Message as Written, MessageId, MessageNumber};
    use shopper_domain::notice::NewNotice;
    use shopper_domain::people::TelegramId;
    use shopper_domain::session::{Session, SessionId, SessionState, TurnId};
    use shopper_domain::task::TaskId;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::agent::Said;
    use crate::repositories::Batches;
    use crate::sessions::SessionTables;
    use crate::sessions::chat_agent::ChatAgent;
    use crate::testing::FakeErrands;

    struct ScriptedChat {
        edition: String,
        said: Said,
        keep: Option<Message>,
        seen: Mutex<Vec<(Vec<Entry>, Vec<Fact>)>>,
    }

    #[async_trait]
    impl ChatAgent for ScriptedChat {
        fn edition(&self) -> &str {
            &self.edition
        }

        fn recap(&self, _: &Person, facts: &[Fact], tasks: &[Task], entries: &[Entry]) -> String {
            format!(
                "recap of {} entries, {} facts, {} tasks",
                entries.len(),
                facts.len(),
                tasks.len()
            )
        }

        async fn answer(
            &self,
            turn: &ChatTurn<'_>,
            journal: &dyn Journal,
        ) -> Result<Said, TurnFailure> {
            self.seen.lock().unwrap().push((turn.entries().to_vec(), Vec::new()));
            if let Some(message) = &self.keep {
                journal
                    .keep(message)
                    .await
                    .map_err(|error| TurnFailure::Journal(error.to_string()))?;
            }
            Ok(self.said.clone())
        }
    }

    fn store() -> FakeErrands {
        FakeErrands::new()
    }

    async fn seed(
        store: &FakeErrands,
        session: &Session,
        notices: &[&str],
    ) -> Result<(), StoreError> {
        let mut batch = Batch::new();
        batch.write(Write::NewSession(session.clone()));
        for notice in notices {
            batch.write(Write::Notice(NewNotice::new(
                session.id(),
                notice,
                true,
                datetime!(2026-12-22 10:00 UTC),
            )));
        }
        store.commit(&batch).await.map_err(|error| StoreError::new("seed", &error.to_string()))
    }

    async fn write(store: &FakeErrands, message: Written) {
        let mut batch = Batch::new();
        batch.write(Write::Message(message));

        store.commit(&batch).await.unwrap();
    }

    fn message(person: TelegramId, number: i64, text: &str) -> Written {
        Written::new(
            MessageId::new(TelegramId::new(1), person, MessageNumber::new(number)),
            text,
        )
    }

    #[tokio::test]
    async fn a_waking_notice_claims_the_session_keeps_each_step_and_releases_with_the_answer() {
        let store = store();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition-1");
        seed(&store, &session, &["How much is a BYD Han?"]).await.unwrap();
        write(
            &store,
            message(john.telegram(), 1, "How much is a BYD Han?"),
        )
        .await;
        let agent = ScriptedChat {
            edition: "edition-1".to_owned(),
            said: Said::new("From 180,000 AED at the dealer today.")
                .with_reaction(Some(Reaction::Done)),
            keep: Some(Message::Model(Reply::new(vec![Block::Text(
                "From 180,000 AED at the dealer today.".to_owned(),
            )]))),
            seen: Mutex::new(Vec::new()),
        };
        let now = datetime!(2026-12-22 10:00 UTC);

        let tables = SessionTables::new(&store, &store, &store, &store);
        let task_tables = crate::tasks::TaskTables::new(&store, &store, &store, &store, &store);
        let turn = TakeTurn::new(tables, task_tables, &store, &store, &store, &agent)
            .run(&john, now)
            .await
            .unwrap();

        let entries = store.entries().await;
        let roles =
            entries.iter().map(|entry| (entry.role(), entry.clear_at())).collect::<Vec<_>>();
        let taken = store.notices().await;
        let answers = store.answers().await;
        let kept =
            crate::repositories::SessionRepository::find(&store, SessionId::chat(john.telegram()))
                .await
                .unwrap()
                .unwrap();
        match turn {
            Turn::Answered(answer) => assert_eq!(
                (answer.text(), answer.reaction()),
                (
                    "From 180,000 AED at the dealer today.",
                    Some(Reaction::Done)
                )
            ),
            other @ (Turn::Idle | Turn::Excused(..) | Turn::Unkept(_)) => panic!("{other:?}"),
        }
        assert_eq!(
            roles,
            [
                (EntryRole::User, None),
                (EntryRole::System, Some(ClearAt::NextUserMessage)),
                (EntryRole::Model, None),
            ]
        );
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].answering(), message(john.telegram(), 1, "").id());
        assert_eq!(
            taken.iter().filter(|notice| notice.turn().is_some()).count(),
            1
        );
        assert_eq!((kept.state(), kept.version()), (SessionState::Idle, 4));
    }

    #[tokio::test]
    async fn a_changed_edition_opens_a_new_chapter_with_a_recap_and_the_facts_noted() {
        let store = store();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "old-edition");
        seed(&store, &session, &[]).await.unwrap();
        let old = Entry::new(
            session.id(),
            1,
            EntryNumber::new(1),
            EntryRole::User,
            r#"[{"type":"text","text":"An older message"}]"#,
        );
        let mut batch = Batch::new();
        batch.write(Write::Entry(old));
        batch.write(Write::RememberedFact(Fact::new(
            john.telegram(),
            "a family with a small child",
            datetime!(2026-12-20 9:00 UTC),
        )));
        batch.write(Write::Notice(NewNotice::new(
            session.id(),
            "And a cheap car?",
            true,
            datetime!(2026-12-22 10:00 UTC),
        )));
        store.commit(&batch).await.unwrap();
        write(&store, message(john.telegram(), 2, "And a cheap car?")).await;
        let agent = ScriptedChat {
            edition: "new-edition".to_owned(),
            said: Said::new("A question for a new chapter."),
            keep: None,
            seen: Mutex::new(Vec::new()),
        };

        let tables = SessionTables::new(&store, &store, &store, &store);
        let tasks = TaskTables::new(&store, &store, &store, &store, &store);
        let turn = TakeTurn::new(tables, tasks, &store, &store, &store, &agent)
            .run(&john, datetime!(2026-12-22 10:00 UTC))
            .await
            .unwrap();

        let entries = store.entries().await;
        let chapter_open = entries.iter().find(|entry| entry.chapter() == 2).unwrap();
        let kept = crate::repositories::SessionRepository::find(&store, session.id())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(turn, Turn::Answered(_)));
        assert_eq!(kept.chapter(), 2);
        assert_eq!(kept.edition(), "new-edition");
        let blocks: serde_json::Value = serde_json::from_str(chapter_open.blocks()).unwrap();
        assert_eq!(blocks[0]["text"], "recap of 1 entries, 1 facts, 0 tasks");
        let seen = agent.seen.lock().unwrap();
        assert_eq!(
            seen[0].0.iter().map(|entry| entry.chapter()).collect::<Vec<_>>(),
            [2, 2, 2]
        );
    }

    #[tokio::test]
    async fn a_working_session_resumes_without_claiming_again_and_releases_with_its_answer() {
        let store = store();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition-1");
        let claimed = session.clone().claim(TurnId::new(Uuid::from_u128(9))).unwrap();
        let mut batch = Batch::new();
        batch.write(Write::NewSession(claimed));
        batch.write(Write::Entry(Entry::new(
            session.id(),
            1,
            EntryNumber::new(1),
            EntryRole::User,
            r#"[{"type":"text","text":"What is a Han?"}]"#,
        )));
        store.commit(&batch).await.unwrap();
        write(&store, message(john.telegram(), 1, "What is a Han?")).await;
        let agent = ScriptedChat {
            edition: "edition-1".to_owned(),
            said: Said::new("A large sedan."),
            keep: None,
            seen: Mutex::new(Vec::new()),
        };

        let tasks = crate::tasks::TaskTables::new(&store, &store, &store, &store, &store);
        let turn = TakeTurn::new(
            SessionTables::new(&store, &store, &store, &store),
            tasks,
            &store,
            &store,
            &store,
            &agent,
        )
        .run(&john, datetime!(2026-12-22 10:00 UTC))
        .await
        .unwrap();

        let entries = store.entries().await;
        let kept = crate::repositories::SessionRepository::find(&store, session.id())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(turn, Turn::Answered(_)));
        assert_eq!(entries.len(), 1);
        assert_eq!(kept.state(), SessionState::Idle);
        assert_eq!(agent.seen.lock().unwrap()[0].0.len(), 1);
    }

    #[tokio::test]
    async fn a_task_report_wakes_the_chat_agent_as_a_written_read_task_call_and_its_answer() {
        let store = store();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition-1");
        let task = TaskId::new(Uuid::from_u128(42));
        let mut batch = Batch::new();
        batch.write(Write::NewSession(session.clone()));
        batch.write(Write::Notice(NewNotice::task_report(
            session.id(),
            task,
            "Task 42 \"A car\" is reported.\nReport: a Camry for 60k.",
            datetime!(2026-12-22 10:00 UTC),
        )));
        store.commit(&batch).await.unwrap();
        write(&store, message(john.telegram(), 1, "Find me a car")).await;
        let agent = ScriptedChat {
            edition: "edition-1".to_owned(),
            said: Said::new("The car task found a Camry for 60k."),
            keep: None,
            seen: Mutex::new(Vec::new()),
        };
        let tables = SessionTables::new(&store, &store, &store, &store);
        let tasks = TaskTables::new(&store, &store, &store, &store, &store);
        let turn = TakeTurn::new(tables, tasks, &store, &store, &store, &agent)
            .run(&john, datetime!(2026-12-22 10:00 UTC))
            .await
            .unwrap();

        assert!(matches!(turn, Turn::Answered(_)));
        let seen = agent.seen.lock().unwrap();
        let entries = &seen[0].0;
        assert_eq!(
            entries.iter().map(|entry| entry.role()).collect::<Vec<_>>(),
            [
                EntryRole::User,
                EntryRole::Model,
                EntryRole::User,
                EntryRole::System
            ]
        );
        let blocks: serde_json::Value = serde_json::from_str(entries[0].blocks()).unwrap();
        assert_eq!(blocks[0]["text"], "(Not from John Doe: a task reported.)");
        let call: serde_json::Value = serde_json::from_str(entries[1].blocks()).unwrap();
        assert_eq!(call[0]["name"], "read_task");
        assert_eq!(call[0]["input"]["task"], task.to_string());
        let answer: serde_json::Value = serde_json::from_str(entries[2].blocks()).unwrap();
        assert!(answer[0]["content"].as_str().unwrap().contains("a Camry for 60k"));
        assert!(!answer[0]["is_error"].as_bool().unwrap());
    }
}
