use std::time::Duration;

use async_trait::async_trait;
use llm::conversation::{Journal, Talk};
use shopper_actions::agent::{AgentError, Said, TurnFailure};
use shopper_actions::sessions::journal::restored;
use shopper_actions::tasks::read_task::TaskReading;
use shopper_actions::tasks::task_agent::{TaskAgent, TaskTurn};
use shopper_domain::entry::Entry;
use shopper_domain::people::Person;

use crate::budget::Budget;
use crate::recap;
use crate::session_talk::SessionTalk;
use crate::task_tools::TaskTools;

pub struct LlmTask<'a> {
    talk: SessionTalk,
    tools: TaskTools<'a>,
}

impl<'a> LlmTask<'a> {
    const INSTRUCTIONS: &'static str = include_str!("task.md");
    const MOST_TIME: Duration = Duration::from_secs(3600);

    pub fn new(talk: Talk, tools: TaskTools<'a>, model: &str, effort: &str) -> Self {
        let talk = SessionTalk::new(
            talk,
            Self::MOST_TIME,
            Self::INSTRUCTIONS,
            &tools.skill_index(),
            tools.tools(),
            tools.server_tools(),
            model,
            effort,
        );

        Self { talk, tools }
    }
}

#[async_trait]
impl TaskAgent for LlmTask<'_> {
    fn edition(&self) -> &str {
        self.talk.edition()
    }

    fn recap(&self, person: &Person, reading: &TaskReading, entries: &[Entry]) -> String {
        recap::task(person, reading, entries)
    }

    async fn answer(
        &self,
        turn: &TaskTurn<'_>,
        journal: &dyn Journal,
    ) -> Result<Said, TurnFailure> {
        let messages =
            restored(turn.entries()).map_err(|error| AgentError::new(&error.to_string()))?;
        let budget = Budget::new(turn.task(), &messages);
        let toolbox = self.tools.for_turn(turn.task().id(), budget, turn.now());

        let (_, words) = self.talk.take(messages, &toolbox, journal, self.talk.until()).await?;

        Ok(Said::new(&words))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::FakeBroker;
    use llm::LlmError;
    use llm::conversation::{
        Block, Calls, Conversation, JournalError, Message, Reply, ServerTool, Talker, Tool,
        ToolCall,
    };
    use serde_json::json;
    use serde_json::value::RawValue;
    use shopper_actions::repositories::{Batches, TaskRepository};
    use shopper_actions::tasks::TaskTables;
    use shopper_actions::tasks::task_agent::TaskAgent;
    use shopper_actions::testing::FakeErrands;
    use shopper_domain::entry::{Entry, EntryNumber, EntryRole};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::session::{Session, SessionId};
    use shopper_domain::task::{PlanMark, Task, TaskId, TaskState};
    use time::macros::datetime;

    use super::*;
    use crate::skills::Skills;
    use crate::task_tools::{TaskBackend, TaskTools};

    struct Scripted {
        replies: Mutex<VecDeque<Result<Reply, LlmError>>>,
    }

    #[async_trait]
    impl Talker for Scripted {
        async fn reply(
            &self,
            _: &Conversation,
            _: &[Tool],
            _: &[ServerTool],
            _: Calls,
        ) -> Result<Reply, LlmError> {
            self.replies.lock().unwrap().pop_front().unwrap()
        }
    }

    struct NullJournal;

    #[async_trait]
    impl Journal for NullJournal {
        async fn keep(&self, _: &Message) -> Result<(), JournalError> {
            Ok(())
        }
    }

    fn raw(json: &str) -> Box<RawValue> {
        RawValue::from_string(json.to_owned()).unwrap()
    }

    #[tokio::test]
    async fn a_task_keeps_its_plan_and_reports_and_then_ends_its_turn_with_a_note() {
        let store = FakeErrands::new();
        let folder = tempfile::tempdir().unwrap();
        let skills = Arc::new(Skills::load(folder.path()).unwrap());
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(uuid::Uuid::from_u128(1)),
            john.telegram(),
            "A car",
            "Under 80k",
            asked,
        );
        let session = Session::new_task(
            SessionId::task(task.id().uuid()),
            john.telegram(),
            "edition",
        );
        let mut batch = shopper_domain::batch::Batch::new();
        batch.write(shopper_domain::batch::Write::NewTask(task.clone()));
        store.commit(&batch).await.unwrap();
        let blocks = json!([{ "type": "text", "text": "Under 80k" }]).to_string();
        let entries = vec![Entry::new(
            session.id(),
            1,
            EntryNumber::new(1),
            EntryRole::User,
            &blocks,
        )];
        let calls = [
            ToolCall::new(
                "c1",
                "plan",
                raw(r#"{"steps":[{"text":"Look for Camrys","mark":"done"}]}"#),
            ),
            ToolCall::new("c2", "report", raw(r#"{"words":"A 2019 Camry for 60k."}"#)),
        ];
        let reply = Ok(Reply::new(calls.iter().cloned().map(Block::Call).collect()));
        let talk = Talk::new(
            Box::new(Scripted {
                replies: Mutex::new(VecDeque::from([
                    reply,
                    Ok(Reply::new(vec![Block::Text("Done.".to_owned())])),
                ])),
            }),
            20,
        );
        let tables = TaskTables::new(&store, &store, &store, &store, &store);
        let tools = TaskTools::new(TaskBackend {
            tables,
            batches: &store,
            markets: &store,
            broker: &broker,
            skills,
            sessions: shopper_actions::sessions::SessionTables::new(&store, &store, &store, &store),
        });
        let agent = LlmTask::new(talk, tools, "claude-opus-5-5", "medium");
        let turn = TaskTurn::new(&task, &session, &entries, datetime!(2026-12-22 10:00 UTC));

        let said = agent.answer(&turn, &NullJournal).await.unwrap();

        assert_eq!(said.words(), "Done.");
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Reported);
        assert_eq!(kept.plan().steps()[0].mark(), PlanMark::Done);
        let reports = store.reports().await;
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].body().words(), Some("A 2019 Camry for 60k."));
        let notices = store.notices().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(
            notices[0].kind(),
            shopper_domain::notice::NoticeKind::TaskReport
        );
    }
}
