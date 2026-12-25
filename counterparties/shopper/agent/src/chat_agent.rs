use std::time::Duration;

use async_trait::async_trait;
use llm::conversation::{Journal, Message, Talk};
use shopper_actions::agent::{AgentError, Said, TurnFailure};
use shopper_actions::sessions::chat_agent::{ChatAgent, ChatTurn};
use shopper_actions::sessions::journal::restored;
use shopper_domain::entry::Entry;
use shopper_domain::memory::Fact;
use shopper_domain::people::Person;
use shopper_domain::task::Task;

use crate::chat_tools::{ChatBackend, ChatTools};
use crate::recap;
use crate::session_talk::SessionTalk;
use crate::stop_checks;

pub struct LlmChat<'a> {
    talk: SessionTalk,
    tools: ChatTools<'a>,
}

impl<'a> LlmChat<'a> {
    const INSTRUCTIONS: &'static str = include_str!("chat.md");
    const MOST_TIME: Duration = Duration::from_secs(120);

    pub fn new(talk: Talk, backend: ChatBackend<'a>, model: &str, effort: &str) -> Self {
        let tools = ChatTools::new(backend);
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
impl ChatAgent for LlmChat<'_> {
    fn edition(&self) -> &str {
        self.talk.edition()
    }

    fn recap(&self, person: &Person, facts: &[Fact], tasks: &[Task], entries: &[Entry]) -> String {
        recap::chat(person, facts, tasks, entries)
    }

    async fn answer(
        &self,
        turn: &ChatTurn<'_>,
        journal: &dyn Journal,
    ) -> Result<Said, TurnFailure> {
        let toolbox =
            self.tools.for_turn(turn.person(), turn.session().id(), turn.asked(), turn.now());
        let until = self.talk.until();
        let kept = restored(turn.entries()).map_err(|error| AgentError::new(&error.to_string()))?;

        let (mut messages, mut words) = self.talk.take(kept, &toolbox, journal, until).await?;

        let mut said = toolbox.said(&words, &messages).await;
        if let Some(reason) = stop_checks::chat_answer(&said) {
            let sent_back = Message::User(format!("(Not from {}: {reason})", turn.person().name()));
            journal
                .keep(&sent_back)
                .await
                .map_err(|error| TurnFailure::Journal(error.to_string()))?;
            messages.push(sent_back);

            (messages, words) = self.talk.take(messages, &toolbox, journal, until).await?;
            said = toolbox.said(&words, &messages).await;
        }

        if said.is_blank() {
            let reason =
                "the model answered with blank space, and neither reacted nor showed anything";
            return Err(AgentError::new(reason).into());
        }

        Ok(said)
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
        Block, Calls, Conversation, JournalError, Reply, ServerTool, Talker, Tool, ToolAnswer,
        ToolCall, ToolOutcome,
    };
    use serde_json::json;
    use serde_json::value::RawValue;
    use shopper_actions::repositories::Batches;
    use shopper_actions::sessions::chat_agent::{ChatAgent, ChatTurn};
    use shopper_actions::sessions::journal::recorded;
    use shopper_actions::tasks::start_task::Buyers;
    use shopper_actions::tasks::task_agent::Buyer;
    use shopper_actions::testing::FakeErrands;
    use shopper_domain::answer::{Reaction, Showing};
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::buying::advice::{Advice, Advised, Verdict};
    use shopper_domain::buying::criteria::Score;
    use shopper_domain::buying::ranking::Place;
    use shopper_domain::entry::{Entry, EntryNumber, EntryRole};
    use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use shopper_domain::memory::Fact;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::session::{Session, SessionId};
    use shopper_domain::task::TaskId;
    use shopper_domain::task_report::{ReportBody, ReportNumber, TaskReport};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::skills::Skills;

    struct Scripted {
        replies: Mutex<VecDeque<Result<Reply, LlmError>>>,
        asked: Mutex<Vec<Asked>>,
    }

    struct Asked {
        server_tools: Vec<String>,
        messages: Vec<String>,
    }

    #[async_trait]
    impl Talker for Scripted {
        async fn reply(
            &self,
            conversation: &Conversation,
            _: &[Tool],
            server_tools: &[ServerTool],
            _: Calls,
        ) -> Result<Reply, LlmError> {
            self.asked.lock().unwrap().push(Asked {
                server_tools: server_tools.iter().map(|tool| tool.name().to_owned()).collect(),
                messages: conversation
                    .messages()
                    .iter()
                    .map(|message| match message {
                        Message::User(text) => format!("user: {text}"),
                        Message::System(text) => format!("system: {text}"),
                        Message::TurnSystem(text) => format!("turn: {text}"),
                        Message::Model(reply) => format!("model: {}", reply.text()),
                        Message::Answers(answers) => format!("answers: {answers:?}"),
                    })
                    .collect(),
            });

            self.replies.lock().unwrap().pop_front().unwrap()
        }
    }

    struct RecordingJournal(Mutex<Vec<String>>);

    #[async_trait]
    impl Journal for RecordingJournal {
        async fn keep(&self, message: &Message) -> Result<(), JournalError> {
            let line = match message {
                Message::User(text) => format!("user: {text}"),
                Message::System(text) => format!("system: {text}"),
                Message::TurnSystem(text) => format!("turn: {text}"),
                Message::Model(reply) => format!("model: {}", reply.text()),
                Message::Answers(answers) => format!("answers: {answers:?}"),
            };
            self.0.lock().unwrap().push(line);
            Ok(())
        }
    }

    fn asked(person: &Person) -> MessageId {
        MessageId::new(TelegramId::new(1), person.telegram(), MessageNumber::new(1))
    }

    fn raw(json: &str) -> Box<RawValue> {
        RawValue::from_string(json.to_owned()).unwrap()
    }

    fn text_entry(number: u32, role: EntryRole, text: &str) -> Entry {
        let id = SessionId::chat(TelegramId::new(100));
        let blocks = json!([{ "type": "text", "text": text }]).to_string();
        Entry::new(id, 1, EntryNumber::new(number), role, &blocks)
    }

    fn reply_text(text: &str) -> Result<Reply, LlmError> {
        Ok(Reply::new(vec![Block::Text(text.to_owned())]))
    }

    fn skill_folder() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder.path().join("cars.md"),
            "What a buyer needs to know of cars.\nGCC spec matters.\n",
        )
        .unwrap();
        folder
    }

    fn chat_agent<'a>(
        replies: Vec<Result<Reply, LlmError>>,
        store: &'a FakeErrands,
        folder: &std::path::Path,
    ) -> (LlmChat<'a>, std::sync::Arc<Scripted>) {
        let scripted = Arc::new(Scripted {
            replies: Mutex::new(replies.into()),
            asked: Mutex::new(Vec::new()),
        });
        let skills = Arc::new(Skills::load(folder).unwrap());
        let talk = Talk::new(Box::new(ScriptedTalker(Arc::clone(&scripted))), 20);
        let broker = Box::leak(Box::new(FakeBroker::new(
            Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("shopper".to_owned()),
            ),
            Vec::new(),
        )));
        let backend = ChatBackend {
            batches: store,
            sessions: store,
            tasks: store.tables(),
            skills,
            buyers: Buyers::new(vec![Buyer::Ranking], "task-edition", "other-edition"),
            broker,
        };
        let agent = LlmChat::new(talk, backend, "claude-opus-5-6", "low");
        (agent, scripted)
    }

    struct ScriptedTalker(std::sync::Arc<Scripted>);

    #[async_trait]
    impl Talker for ScriptedTalker {
        async fn reply(
            &self,
            conversation: &Conversation,
            tools: &[Tool],
            server_tools: &[ServerTool],
            calls: Calls,
        ) -> Result<Reply, LlmError> {
            self.0.reply(conversation, tools, server_tools, calls).await
        }
    }

    #[tokio::test]
    async fn the_chat_agent_answers_with_server_tools_and_keeps_its_words_plain() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition");
        let entries = vec![text_entry(1, EntryRole::User, "How much is a BYD Han?")];
        let (agent, scripted) = chat_agent(
            vec![reply_text(
                "From 180,000 AED, as their site says today: https://example.com/han",
            )],
            &store,
            folder.path(),
        );
        let journal = RecordingJournal(Mutex::new(Vec::new()));
        let turn = ChatTurn::new(
            &john,
            &session,
            &entries,
            datetime!(2026-12-22 10:00 UTC),
            asked(&john),
        );

        let said = agent.answer(&turn, &journal).await.unwrap();

        assert_eq!(
            said.words(),
            "From 180,000 AED, as their site says today: https://example.com/han"
        );
        let asked = scripted.asked.lock().unwrap();
        assert_eq!(asked[0].server_tools, ["web_search", "web_fetch"]);
        assert_eq!(
            *journal.0.lock().unwrap(),
            ["model: From 180,000 AED, as their site says today: https://example.com/han"]
        );
    }

    #[tokio::test]
    async fn tools_remember_forget_react_and_read_a_skill_and_the_store_hears_of_them() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition");
        let entries = vec![text_entry(
            1,
            EntryRole::User,
            "We have a small child, and what about cars?",
        )];
        let mut batch = shopper_domain::batch::Batch::new();
        batch.write(shopper_domain::batch::Write::RememberedFact(Fact::new(
            john.telegram(),
            "lives in Abu Dhabi",
            datetime!(2026-12-20 9:00 UTC),
        )));
        shopper_actions::repositories::Batches::commit(&store, &batch).await.unwrap();
        let calls = [
            ToolCall::new(
                "c1",
                "remember",
                raw(r#"{"fact":"a family with a small child"}"#),
            ),
            ToolCall::new("c2", "forget", raw(r#"{"fact":"lives in Abu Dhabi"}"#)),
            ToolCall::new("c3", "read_skill", raw(r#"{"name":"cars"}"#)),
            ToolCall::new("c4", "react", raw(r#"{"emoji":"👌"}"#)),
        ];
        let first = Ok(Reply::new(calls.iter().cloned().map(Block::Call).collect()));
        let (agent, _) = chat_agent(vec![first, reply_text("Noted.")], &store, folder.path());
        let journal = RecordingJournal(Mutex::new(Vec::new()));
        let turn = ChatTurn::new(
            &john,
            &session,
            &entries,
            datetime!(2026-12-22 10:00 UTC),
            asked(&john),
        );

        let said = agent.answer(&turn, &journal).await.unwrap();

        let facts = shopper_actions::repositories::FactRepository::facts(&store, john.telegram())
            .await
            .unwrap();
        assert_eq!(
            facts.iter().map(Fact::text).collect::<Vec<_>>(),
            ["a family with a small child"]
        );
        assert_eq!(
            said.reaction().map(shopper_domain::answer::Reaction::emoji),
            Some("👌")
        );
        let journal = journal.0.lock().unwrap();
        assert!(journal[1].contains("Noted as a fact: a family with a small child"));
        assert!(journal[1].contains("Forgotten: lives in Abu Dhabi"));
        assert!(journal[1].contains("What a buyer needs to know of cars."));
    }

    #[tokio::test]
    async fn markdown_in_the_last_words_sends_the_agent_back_once_told_what_broke() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition");
        let entries = vec![text_entry(1, EntryRole::User, "Tell me.")];
        let (agent, scripted) = chat_agent(
            vec![reply_text("# It is great."), reply_text("It is great.")],
            &store,
            folder.path(),
        );
        let journal = RecordingJournal(Mutex::new(Vec::new()));
        let turn = ChatTurn::new(
            &john,
            &session,
            &entries,
            datetime!(2026-12-22 10:00 UTC),
            asked(&john),
        );

        let said = agent.answer(&turn, &journal).await.unwrap();

        assert_eq!(said.words(), "It is great.");
        assert_eq!(scripted.asked.lock().unwrap().len(), 2);
        let journal = journal.0.lock().unwrap();
        assert!(journal[1].starts_with("user: (Not from John Doe: line 1 has a Markdown heading"));
        assert_eq!(journal[2], "model: It is great.");
    }

    #[tokio::test]
    async fn a_stored_final_reply_is_returned_without_asking_again_and_an_unanswered_call_is_answered_after_a_restart()
     {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition");
        let final_entries = vec![
            text_entry(1, EntryRole::User, "Hi"),
            text_entry(2, EntryRole::Model, "Hello."),
        ];
        let (agent, scripted) = chat_agent(vec![], &store, folder.path());
        let journal = RecordingJournal(Mutex::new(Vec::new()));
        let turn = ChatTurn::new(
            &john,
            &session,
            &final_entries,
            datetime!(2026-12-22 10:00 UTC),
            asked(&john),
        );

        let said = agent.answer(&turn, &journal).await.unwrap();

        assert_eq!(said.words(), "Hello.");
        assert!(scripted.asked.lock().unwrap().is_empty());
        assert!(journal.0.lock().unwrap().is_empty());

        let call = json!([{
            "type": "tool_use",
            "id": "c1",
            "name": "remember",
            "input": { "fact": "lives in Dubai" }
        }])
        .to_string();
        let call_entry = Entry::new(
            session.id(),
            1,
            EntryNumber::new(2),
            EntryRole::Model,
            &call,
        );
        let entries = vec![
            text_entry(1, EntryRole::User, "I live in Dubai"),
            call_entry,
        ];
        let (agent, scripted) = chat_agent(vec![reply_text("Noted.")], &store, folder.path());
        let journal = RecordingJournal(Mutex::new(Vec::new()));
        let turn = ChatTurn::new(
            &john,
            &session,
            &entries,
            datetime!(2026-12-22 10:00 UTC),
            asked(&john),
        );

        let said = agent.answer(&turn, &journal).await.unwrap();

        assert_eq!(said.words(), "Noted.");
        let asked = scripted.asked.lock().unwrap();
        assert!(asked[0].messages.last().unwrap().starts_with("answers:"));
        assert!(asked[0].messages.last().unwrap().contains("not known whether this ran"));
        assert!(journal.0.lock().unwrap()[0].contains("not known whether this ran"));
    }

    #[tokio::test]
    async fn a_turn_that_only_reacts_and_shows_keeps_what_it_asked_for_before_a_restart() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition");

        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A car",
            "Under 80k",
            asked(&john),
        );
        let dubizzle = CounterpartyId::new("dubizzle");
        let place = FindingPlace::new(OrderId::new(Uuid::from_u128(2)), 1);
        let camry = Listing::new(
            task.id(),
            ListingNumber::new(1),
            ItemId::found(&dubizzle, None, place),
            dubizzle,
            place,
            "Camry 2019",
            None,
        );
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::Listing(camry));
        store.commit(&batch).await.unwrap();

        let show = json!({ "task": task.id().to_string(), "numbers": [1] }).to_string();
        let calls = vec![
            ToolCall::new("c1", "react", raw(r#"{"emoji":"👌"}"#)),
            ToolCall::new("c2", "show_listings", raw(&show)),
            ToolCall::new("c3", "show_listings", raw(&show)),
        ];
        let answers = calls
            .iter()
            .map(|call| ToolAnswer::new(call, ToolOutcome::Done("Fine.".to_owned())))
            .collect();
        let entries = [
            Message::User("Show me the Camry".to_owned()),
            Message::TurnSystem("It is noon.".to_owned()),
            Message::Model(Reply::new(calls.into_iter().map(Block::Call).collect())),
            Message::Answers(answers),
        ]
        .iter()
        .zip(1..)
        .map(|(message, number)| {
            let (role, clear_at, blocks) = recorded(message).unwrap();
            Entry::new(session.id(), 1, EntryNumber::new(number), role, &blocks)
                .with_clear_at(clear_at)
        })
        .collect::<Vec<_>>();

        let silent = Ok(Reply::new(Vec::new()));
        let (agent, _) = chat_agent(vec![silent], &store, folder.path());
        let now = datetime!(2026-12-22 10:00 UTC);
        let turn = ChatTurn::new(&john, &session, &entries, now, asked(&john));

        let said = agent.answer(&turn, &RecordingJournal(Mutex::new(Vec::new()))).await.unwrap();

        assert_eq!(
            said,
            Said::new("")
                .with_reaction(Some(Reaction::Done))
                .with_showings(vec![Showing::Listing(task.id(), ListingNumber::new(1))])
        );
    }

    #[tokio::test]
    async fn an_advice_shown_without_a_word_sends_the_agent_back_for_its_words() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let john = Person::new("John Doe", TelegramId::new(100));
        let session = Session::new_chat(john.telegram(), "edition");
        let entries = vec![text_entry(1, EntryRole::User, "What did you find?")];

        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A car",
            "Under 80k",
            asked(&john),
        );
        let camry = ListingNumber::new(1);
        let nearest = Advised::restored(
            "Camry 2019",
            Vec::new(),
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
            Place::restored(camry, Vec::new(), Vec::new(), Vec::new(), true),
            Vec::new(),
        );
        let advice = Advice::restored(
            "Nothing yet",
            Verdict::NothingYet {
                nearest: Some(nearest),
            },
            None,
            Vec::new(),
            Score::new(70),
            Vec::new(),
            1,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let body = ReportBody::Advice(Box::new(advice));
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::TaskReport(TaskReport::new(
            task.id(),
            ReportNumber::new(1),
            body,
        )));
        store.commit(&batch).await.unwrap();

        let show = json!({ "task": task.id().to_string() }).to_string();
        let call = ToolCall::new("c1", "show_advice", raw(&show));
        let (agent, _) = chat_agent(
            vec![
                Ok(Reply::new(vec![Block::Call(call)])),
                Ok(Reply::new(Vec::new())),
                reply_text("Take the **Camry**."),
            ],
            &store,
            folder.path(),
        );
        let journal = RecordingJournal(Mutex::new(Vec::new()));
        let now = datetime!(2026-12-22 10:00 UTC);
        let turn = ChatTurn::new(&john, &session, &entries, now, asked(&john));

        let said = agent.answer(&turn, &journal).await.unwrap();

        let advised = Showing::Advised(task.id(), camry);
        assert_eq!(
            said,
            Said::new("Take the **Camry**.").with_showings(vec![advised])
        );
        let sent_back =
            "user: (Not from John Doe: you show what was advised and say nothing of it.";
        assert!(journal.0.lock().unwrap()[2].starts_with(sent_back));
    }

    #[test]
    fn the_edition_changes_with_the_model_effort_skills_or_tools() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let (agent, _) = chat_agent(vec![], &store, folder.path());
        let skills = Arc::new(Skills::load(folder.path()).unwrap());
        let broker = Box::leak(Box::new(FakeBroker::new(
            Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("shopper".to_owned()),
            ),
            Vec::new(),
        )));
        let backend = ChatBackend {
            batches: &store,
            sessions: &store,
            tasks: store.tables(),
            skills,
            buyers: Buyers::new(vec![Buyer::Ranking], "task-edition", "other-edition"),
            broker,
        };
        let other = LlmChat::new(
            Talk::new(
                Box::new(Scripted {
                    replies: Mutex::new(VecDeque::new()),
                    asked: Mutex::new(Vec::new()),
                }),
                20,
            ),
            backend,
            "claude-sonnet-5-6",
            "low",
        );

        assert_ne!(agent.edition(), other.edition());
        assert_eq!(agent.edition(), agent.edition());
    }
}
