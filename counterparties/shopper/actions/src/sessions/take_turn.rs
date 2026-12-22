use llm::conversation::{Message, ToolOutcome};
use shopper_domain::answer::Answer;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::entry::{ClearAt, Entry, EntryNumber, EntryRole};
use shopper_domain::notice::{Notice, NoticeKind};
use shopper_domain::people::Person;
use shopper_domain::session::{Session, SessionId, SessionState, TurnId};
use shopper_domain::transcript::Transcript;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::tasks::TaskTables;

use crate::agent::AgentError;
use crate::repositories::{AnswerRepository, Batches, CommitError, MessageRepository, StoreError};

use super::SessionTables;
use super::chat_agent::{ChatAgent, ChatTurn, TurnFailure};
use super::journal::{SessionWriter, recorded};
use super::release_sessions::ReleaseSessions;

// a chapter opens anew once its transcript is past this many tokens, counted at four characters each
const MOST_TOKENS: usize = 100_000;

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

        let (session, current, next_number) = match session.state() {
            SessionState::Idle => {
                let Some(claimed) = self.claim(person, session, now).await? else {
                    return Ok(Turn::Idle);
                };
                claimed
            }
            SessionState::Working { .. } => {
                let current = self.tables.entries.chapter(id, session.chapter()).await?;
                let next = self.tables.entries.next_number(id).await?;
                (session, current, next)
            }
        };

        let writer = SessionWriter::new(self.batches, session.clone(), next_number);
        let turn = ChatTurn::new(person, &session, &current, now, answering);
        let said = self.agent.answer(&turn, &writer).await;
        let session = writer.session().await;
        let release = ReleaseSessions::new(self.batches);

        match said {
            Ok(said) => {
                let answer = Answer::new(answering, said.words()).with_reaction(said.reaction());
                let Some(_) = release.run(session, Some(&answer)).await? else {
                    return Ok(Turn::Unkept(
                        "the session was changed by someone else".to_owned(),
                    ));
                };

                Ok(Turn::Answered(answer))
            }
            Err(TurnFailure::Model(error)) => {
                let excuse =
                    "Sorry, I can't answer just now. Please write again in a little while.";
                let answer = Answer::new(answering, excuse);
                let Some(_) = release.run(session, Some(&answer)).await? else {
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
    ) -> Result<Option<(Session, Vec<Entry>, EntryNumber)>, StoreError> {
        let id = session.id();
        let notices = self.tables.notices.untaken(id).await?;
        if !notices.iter().any(Notice::wakes) {
            return Ok(None);
        }

        let chapter_entries = self.tables.entries.chapter(id, session.chapter()).await?;
        let next = self.tables.entries.next_number(id).await?;
        let tokens =
            chapter_entries.iter().map(|entry| entry.blocks().chars().count()).sum::<usize>() / 4;
        let rotate = session.edition() != self.agent.edition() || tokens > MOST_TOKENS;

        let turn = TurnId::new(Uuid::new_v4());
        let mut pending_entries = Vec::new();
        let mut number = next;

        let session = if rotate {
            let facts = self.tables.facts.facts(person.telegram()).await?;
            let recap = self.agent.recap(person, &facts, &chapter_entries);
            pending_entries.push(Entry::new(
                id,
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
            .map_err(|error| StoreError::new("claim a session", &error.to_string()))?;

        let words = notices
            .iter()
            .filter(|notice| notice.kind() == NoticeKind::Words)
            .map(Notice::text)
            .collect::<Vec<_>>()
            .join("\n\n");
        let reports = notices
            .iter()
            .filter(|notice| notice.kind() == NoticeKind::TaskReport)
            .collect::<Vec<_>>();
        let said = if words.is_empty() && !reports.is_empty() {
            format!("(Not from {}: a task reported.)", person.name())
        } else {
            words
        };
        pending_entries.push(Entry::new(
            id,
            chapter,
            number,
            EntryRole::User,
            &text_blocks(&said),
        ));
        number = number.next();

        for notice in &reports {
            let Some(task) = notice.task() else {
                continue;
            };
            let input = serde_json::value::RawValue::from_string(
                serde_json::json!({ "task": task.to_string() }).to_string(),
            )
            .map_err(|error| StoreError::new("write a read_task call", &error.to_string()))?;
            let call_id = format!("report-{}", notice.id().value());
            let (calling, answer) = Message::written_call(
                &call_id,
                "read_task",
                input,
                ToolOutcome::Done(notice.text().to_owned()),
            );
            for message in [&calling, &answer] {
                let (role, clear_at, blocks) = recorded(message)
                    .map_err(|error| StoreError::new("record a report", &error.to_string()))?;
                pending_entries
                    .push(Entry::new(id, chapter, number, role, &blocks).with_clear_at(clear_at));
                number = number.next();
            }
        }

        let open = self.tasks.tasks.open(person.telegram()).await?;
        let standing = standing_text(now, &open);
        pending_entries.push(
            Entry::new(
                id,
                chapter,
                number,
                EntryRole::System,
                &text_blocks(&standing),
            )
            .with_clear_at(Some(ClearAt::NextUserMessage)),
        );
        number = number.next();

        let mut batch = Batch::new();
        batch.write(Write::ChangedSession(claimed.clone()));
        for entry in &pending_entries {
            batch.write(Write::Entry(entry.clone()));
        }
        for notice in &notices {
            batch.write(Write::TakenNotice(notice.clone().taken(turn)));
        }

        match self.batches.commit(&batch).await {
            Ok(()) => {}
            Err(CommitError::OutdatedSession(_)) => return Ok(None),
            Err(error) => {
                return Err(StoreError::new("claim a session", &error.to_string()));
            }
        }

        let mut conversation = chapter_entries;
        if rotate {
            conversation = pending_entries;
        } else {
            conversation.extend(pending_entries);
        }

        Ok(Some((claimed, conversation, number)))
    }

    async fn waiting_message(
        &self,
        person: &Person,
    ) -> Result<Option<shopper_domain::message::MessageId>, StoreError> {
        let messages = self.messages.recent(person.telegram(), Transcript::SHOWN).await?;
        let latest = messages.last().map(|message| message.id());
        let answers = self.answers.recent(person.telegram(), Transcript::SHOWN).await?;
        let transcript = Transcript::new(messages, answers);

        Ok(transcript.waiting().last().map(|message| message.id()).or(latest))
    }
}

fn text_blocks(text: &str) -> String {
    serde_json::json!([{ "type": "text", "text": text }]).to_string()
}

fn standing_text(now: OffsetDateTime, open: &[shopper_domain::task::Task]) -> String {
    let offset = UtcOffset::from_hms(4, 0, 0).unwrap_or(UtcOffset::UTC);
    let dubai = now.to_offset(offset);
    let date = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dubai.year(),
        u8::from(dubai.month()),
        dubai.day(),
        dubai.hour(),
        dubai.minute()
    );
    let tasks = match open {
        [] => "No tasks are open for them.".to_owned(),
        tasks => format!(
            "Their open tasks:\n{}",
            tasks
                .iter()
                .map(|task| format!(
                    "- {} \"{}\": {}",
                    task.id(),
                    task.title(),
                    task.state().name()
                ))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    };

    format!("It is {date} in Dubai (UTC+4).\n{tasks}")
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use llm::conversation::{Block, Journal, Message, Reply};
    use shopper_domain::answer::Reaction;
    use shopper_domain::batch::{Batch, Write};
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
    use crate::testing::{FakeErrands, FakeMessages};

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

        fn recap(&self, _: &Person, facts: &[Fact], entries: &[Entry]) -> String {
            format!("recap of {} entries, {} facts", entries.len(), facts.len())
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

    fn message(person: TelegramId, number: i64, text: &str) -> Written {
        Written::new(
            MessageId::new(TelegramId::new(1), person, MessageNumber::new(number)),
            text,
        )
    }

    #[tokio::test]
    async fn a_waking_notice_claims_the_session_keeps_each_step_and_releases_with_the_answer() {
        let store = store();
        let messages = FakeMessages::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition-1");
        seed(&store, &session, &["How much is a BYD Han?"]).await.unwrap();
        messages.add(&message(john.telegram(), 1, "How much is a BYD Han?")).await.unwrap();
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
        let turn = TakeTurn::new(tables, task_tables, &messages, &store, &store, &agent)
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
        let messages = FakeMessages::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "old-edition");
        seed(&store, &session, &[]).await.unwrap();
        let old = Entry::new(
            session.id(),
            1,
            EntryNumber::new(1),
            EntryRole::User,
            &text_blocks("An older message"),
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
        messages.add(&message(john.telegram(), 2, "And a cheap car?")).await.unwrap();
        let agent = ScriptedChat {
            edition: "new-edition".to_owned(),
            said: Said::new("A question for a new chapter."),
            keep: None,
            seen: Mutex::new(Vec::new()),
        };

        let tables = SessionTables::new(&store, &store, &store, &store);
        let tasks = TaskTables::new(&store, &store, &store, &store, &store);
        let turn = TakeTurn::new(tables, tasks, &messages, &store, &store, &agent)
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
        assert_eq!(blocks[0]["text"], "recap of 1 entries, 1 facts");
        let seen = agent.seen.lock().unwrap();
        assert_eq!(
            seen[0].0.iter().map(|entry| entry.chapter()).collect::<Vec<_>>(),
            [2, 2, 2]
        );
    }
    #[tokio::test]
    async fn a_working_session_resumes_without_claiming_again_and_releases_with_its_answer() {
        let store = store();
        let messages = FakeMessages::new();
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
            &text_blocks("What is a Han?"),
        )));
        store.commit(&batch).await.unwrap();
        messages.add(&message(john.telegram(), 1, "What is a Han?")).await.unwrap();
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
            &messages,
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
        let messages = FakeMessages::new();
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
        messages.add(&message(john.telegram(), 1, "Find me a car")).await.unwrap();
        let agent = ScriptedChat {
            edition: "edition-1".to_owned(),
            said: Said::new("The car task found a Camry for 60k."),
            keep: None,
            seen: Mutex::new(Vec::new()),
        };
        let tables = SessionTables::new(&store, &store, &store, &store);
        let tasks = TaskTables::new(&store, &store, &store, &store, &store);
        let turn = TakeTurn::new(tables, tasks, &messages, &store, &store, &agent)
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
