use async_trait::async_trait;
use llm::conversation::{Block, Journal, Message, Reply, ToolCall};
use serde_json::value::RawValue;
use shopper_actions::agent::{AgentError, Said, TurnFailure};
use shopper_actions::sessions::SessionTables;
use shopper_actions::sessions::chat_agent::{ChatAgent, ChatTurn};
use shopper_actions::sessions::journal::restored;
use shopper_actions::sessions::take_turn::TakeTurn;
use shopper_actions::tasks::TaskTables;
use shopper_domain::batch::Write;
use shopper_domain::entry::Entry;
use shopper_domain::memory::Fact;
use shopper_domain::message::{Message as Written, MessageId, MessageNumber};
use shopper_domain::people::{Person, TelegramId};
use shopper_domain::session::SessionId;
use shopper_domain::task::Task;
use time::macros::datetime;
use tokio::sync::Mutex;

use crate::seeded::Seeded;

struct CutOffInATool {
    transcripts: Mutex<Vec<Vec<&'static str>>>,
}

#[async_trait]
impl ChatAgent for CutOffInATool {
    fn edition(&self) -> &str {
        "edition"
    }

    fn recap(&self, _: &Person, _: &[Fact], _: &[Task], _: &[Entry]) -> String {
        String::new()
    }

    async fn answer(
        &self,
        turn: &ChatTurn<'_>,
        journal: &dyn Journal,
    ) -> Result<Said, TurnFailure> {
        let messages = restored(turn.entries()).unwrap();
        let transcript = messages
            .iter()
            .map(|message| match message {
                Message::User(_) => "user",
                Message::System(_) | Message::TurnSystem(_) => "system",
                Message::Model(_) => "model",
                Message::Answers(_) => "answers",
            })
            .collect();
        self.transcripts.lock().await.push(transcript);

        let input = RawValue::from_string("{}".to_owned()).unwrap();
        let call = Block::Call(ToolCall::new("c1", "show_picks", input));
        journal.keep(&Message::Model(Reply::new(vec![call]))).await.unwrap();

        Err(AgentError::new("the turn ran past its 120 s").into())
    }
}

#[tokio::test]
async fn a_chapter_left_with_a_call_nobody_answered_is_followed_by_a_new_one_from_its_recap() {
    let seeded = Seeded::new(Seeded::task()).await;
    let now = datetime!(2026-01-01 10:00 UTC);
    let database = &seeded.database;
    let sessions = database.sessions();
    let entries = database.entries();
    let notices = database.notices();
    let facts = database.facts();
    let tasks = database.tasks();
    let searches = database.task_searches();
    let listings = database.listings();
    let reports = database.task_reports();
    let schedules = database.watch_schedules();
    let messages = database.messages();
    let answers = database.answers();
    let batches = database.batches();
    let agent = CutOffInATool {
        transcripts: Mutex::new(Vec::new()),
    };
    let take_turn = TakeTurn::new(
        SessionTables::new(&sessions, &entries, &notices, &facts),
        TaskTables::new(&tasks, &searches, &listings, &reports, &schedules),
        &messages,
        &answers,
        &batches,
        &agent,
    );

    for number in [1, 2] {
        let john = seeded.john.telegram();
        let id = MessageId::new(TelegramId::new(1), john, MessageNumber::new(number));
        seeded.write(Write::Message(Written::new(id, "Hello"))).await;
        seeded.notify(SessionId::chat(john), "Hello", now).await;

        take_turn.run(&seeded.john, now).await.unwrap();
    }

    let transcripts = agent.transcripts.lock().await;
    assert_eq!(
        *transcripts,
        [vec!["user", "system"], vec!["user", "user", "system"]]
    );
}
