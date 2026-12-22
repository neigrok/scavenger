use std::time::Duration;

use async_trait::async_trait;
use llm::conversation::{Conversation, Ending, Journal, Message, Talk, ToolAnswer, ToolOutcome};
use serde_json::json;
use sha2::{Digest, Sha256};
use shopper_actions::agent::{AgentError, Said};
use shopper_actions::sessions::chat_agent::{ChatAgent, ChatTurn, TurnFailure};
use shopper_domain::entry::Entry;
use shopper_domain::memory::Fact;
use shopper_domain::people::Person;

use crate::chat_tools::{ChatBackend, ChatTools};
use crate::recap;
use crate::stop_checks;
use crate::text;

const INSTRUCTIONS: &str = include_str!("chat.md");
const RESTART_ANSWER: &str =
    "Not known whether this ran: the shopper restarted. Check before doing it again.";
const MOST_TIME: Duration = Duration::from_secs(120);

pub struct LlmChat<'a> {
    talk: Talk,
    tools: ChatTools<'a>,
    reference: String,
    edition: String,
}

impl<'a> LlmChat<'a> {
    pub fn new(talk: Talk, backend: ChatBackend<'a>, model: &str, effort: &str) -> Self {
        let tools = ChatTools::new(backend);
        let reference = format!(
            "What a buyer needs to know of a field, read by name with read_skill when the work calls for it:\n{}",
            tools.skill_index()
        );
        let edition = digest(
            model,
            effort,
            &reference,
            tools.tools(),
            tools.server_tools(),
        );

        Self {
            talk,
            tools,
            reference,
            edition,
        }
    }

    fn conversation(&self, messages: Vec<Message>) -> Conversation {
        Conversation::new(INSTRUCTIONS.to_owned(), self.reference.clone(), messages)
    }
}

fn digest(
    model: &str,
    effort: &str,
    reference: &str,
    tools: &[llm::conversation::Tool],
    server_tools: &[llm::conversation::ServerTool],
) -> String {
    let tools = tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name(),
                "description": tool.description(),
                "input_schema": tool.input_schema(),
            })
        })
        .chain(server_tools.iter().map(llm::conversation::ServerTool::spec))
        .collect::<Vec<_>>();
    let tools = serde_json::to_string(&tools).unwrap_or_default();

    let mut sha256 = Sha256::new();
    for part in [model, effort, INSTRUCTIONS, reference, &tools] {
        sha256.update((part.len() as u64).to_le_bytes());
        sha256.update(part.as_bytes());
    }

    sha256.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

#[async_trait]
impl ChatAgent for LlmChat<'_> {
    fn edition(&self) -> &str {
        &self.edition
    }

    fn recap(&self, person: &Person, facts: &[Fact], entries: &[Entry]) -> String {
        recap::chat(person, facts, entries)
    }

    async fn answer(
        &self,
        turn: &ChatTurn<'_>,
        journal: &dyn Journal,
    ) -> Result<Said, TurnFailure> {
        let taking = self.take_turn(turn, journal);
        match tokio::time::timeout(MOST_TIME, taking).await {
            Ok(answered) => answered,
            Err(_) => Err(TurnFailure::Model(AgentError::new(&format!(
                "the turn ran past its {} s",
                MOST_TIME.as_secs()
            )))),
        }
    }
}

impl LlmChat<'_> {
    async fn take_turn(
        &self,
        turn: &ChatTurn<'_>,
        journal: &dyn Journal,
    ) -> Result<Said, TurnFailure> {
        let toolbox =
            self.tools.for_turn(turn.person(), turn.session().id(), turn.asked(), turn.now());
        let mut messages = text::messages(turn.entries())
            .map_err(|error| TurnFailure::Model(AgentError::new(&error.to_string())))?;

        let mut reply = match messages.last().cloned() {
            Some(Message::Model(reply)) if !reply.is_paused() && reply.calls().is_empty() => {
                Some(reply)
            }
            Some(Message::Model(reply)) if !reply.is_paused() && !reply.calls().is_empty() => {
                let answers = reply
                    .calls()
                    .into_iter()
                    .map(|call| {
                        ToolAnswer::new(call, ToolOutcome::Failed(RESTART_ANSWER.to_owned()))
                    })
                    .collect();
                let message = Message::Answers(answers);
                journal
                    .keep(&message)
                    .await
                    .map_err(|error| TurnFailure::Journal(error.to_string()))?;
                messages.push(message);
                None
            }
            _ => None,
        };

        let mut checked = false;
        loop {
            let latest = match reply.take() {
                Some(reply) => reply,
                None => {
                    let conversation = self.conversation(messages.clone());
                    let ended = self.talk.turn(conversation, &toolbox, journal).await;
                    match ended.ending() {
                        Ending::Replied(reply) => {
                            messages.extend(ended.steps().iter().cloned());
                            messages.push(Message::Model(reply.clone()));
                            reply.clone()
                        }
                        Ending::Failed(error) => {
                            return Err(TurnFailure::Model(AgentError::new(&error.to_string())));
                        }
                        Ending::Unkept(error) => {
                            return Err(TurnFailure::Journal(error.to_string()));
                        }
                    }
                }
            };

            if let Some(reason) = stop_checks::chat_words(&latest.text())
                && !checked
            {
                checked = true;
                let harness = format!("(Not from {}: {})", turn.person().name(), reason);
                let message = Message::User(harness);
                journal
                    .keep(&message)
                    .await
                    .map_err(|error| TurnFailure::Journal(error.to_string()))?;
                messages.push(message);
                continue;
            }

            let words = latest.text().trim().to_owned();
            let reaction = toolbox.reaction().await;
            if words.is_empty() && reaction.is_none() {
                return Err(TurnFailure::Model(AgentError::new(
                    "the model answered with blank space, and reacted with nothing",
                )));
            }

            return Ok(Said::new(&words).with_reaction(reaction));
        }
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
        Block, Calls, Conversation, JournalError, Reply, ServerTool, Talker, Tool, ToolCall,
    };
    use serde_json::json;
    use serde_json::value::RawValue;
    use shopper_actions::sessions::chat_agent::{ChatAgent, ChatTurn};
    use shopper_actions::tasks::TaskTables;
    use shopper_actions::testing::{FakeChat, FakeErrands};
    use shopper_domain::entry::{Entry, EntryNumber, EntryRole};
    use shopper_domain::memory::Fact;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::session::{Session, SessionId};
    use time::macros::datetime;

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
        let chat = Box::leak(Box::new(FakeChat::new()));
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
            tasks: TaskTables::new(store, store, store, store, store),
            skills,
            task_edition: "task-edition".to_owned(),
            chat,
            showings: store,
            broker,
        };
        let agent = LlmChat::new(talk, backend, "claude-opus-5-5", "low");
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
            vec![reply_text("It is **great**."), reply_text("It is great.")],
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
        assert!(
            journal[1].starts_with("user: (Not from John Doe: line 1 has Markdown in it (bold)")
        );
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
        assert!(asked[0].messages.last().unwrap().contains("Not known whether this ran"));
        assert!(journal.0.lock().unwrap()[0].contains("Not known whether this ran"));
    }

    #[test]
    fn the_edition_changes_with_the_model_effort_skills_or_tools() {
        let store = FakeErrands::new();
        let folder = skill_folder();
        let (agent, _) = chat_agent(vec![], &store, folder.path());
        let skills = Arc::new(Skills::load(folder.path()).unwrap());
        let chat = Box::leak(Box::new(FakeChat::new()));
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
            tasks: TaskTables::new(&store, &store, &store, &store, &store),
            skills,
            task_edition: "task-edition".to_owned(),
            chat,
            showings: &store,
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
            "claude-sonnet-5-5",
            "low",
        );

        assert_ne!(agent.edition(), other.edition());
        assert_eq!(agent.edition(), agent.edition());
    }
}
