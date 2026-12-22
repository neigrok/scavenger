use async_trait::async_trait;
use llm::LlmError;
use llm::conversation::{
    Block, Journal, JournalError, Message, Reply, ToolAnswer, ToolCall, ToolOutcome,
};
use serde_json::Value;
use serde_json::value::RawValue;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::entry::{ClearAt, Entry, EntryNumber, EntryRole};
use shopper_domain::session::Session;
use tokio::sync::Mutex;

use crate::repositories::Batches;

// a message as stored in a session's transcript: its role, whether it clears at the next user message, and its blocks
// as the API had them
pub fn recorded(message: &Message) -> Result<(EntryRole, Option<ClearAt>, String), JournalError> {
    let unreadable = |error: serde_json::Error| JournalError::new(&error.to_string());

    match message {
        Message::User(text) => {
            let blocks = serde_json::to_string(&vec![text_block(text)]).map_err(unreadable)?;
            Ok((EntryRole::User, None, blocks))
        }
        Message::System(text) => {
            let blocks = serde_json::to_string(&vec![text_block(text)]).map_err(unreadable)?;
            Ok((EntryRole::System, None, blocks))
        }
        Message::TurnSystem(text) => {
            let blocks = serde_json::to_string(&vec![text_block(text)]).map_err(unreadable)?;
            Ok((EntryRole::System, Some(ClearAt::NextUserMessage), blocks))
        }
        Message::Model(reply) => {
            let blocks = reply_blocks(reply).map_err(unreadable)?;
            Ok((EntryRole::Model, None, blocks))
        }
        Message::Answers(answers) => {
            let blocks = answers
                .iter()
                .map(|answer| {
                    let (content, is_error) = match answer.outcome() {
                        ToolOutcome::Done(text) => (text.as_str(), false),
                        ToolOutcome::Failed(reason) => (reason.as_str(), true),
                    };
                    serde_json::json!({
                        "type": "tool_result",
                        "tool_use_id": answer.call_id(),
                        "content": content,
                        "is_error": is_error,
                    })
                    .to_string()
                })
                .collect::<Vec<_>>()
                .join(",");
            Ok((EntryRole::User, None, format!("[{blocks}]")))
        }
    }
}

fn text_block(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "text", "text": text })
}

fn reply_blocks(reply: &Reply) -> Result<String, serde_json::Error> {
    if let Some(raw) = reply.raw_blocks() {
        let blocks = raw.iter().map(|block| block.get()).collect::<Vec<_>>().join(",");
        return Ok(format!("[{blocks}]"));
    }

    let blocks = reply
        .blocks()
        .iter()
        .map(|block| {
            Ok(match block {
                Block::Text(text) => text_block(text).to_string(),
                Block::Call(call) => format!(
                    r#"{{"type":"tool_use","id":{},"name":{},"input":{}}}"#,
                    serde_json::to_string(call.id())?,
                    serde_json::to_string(call.name())?,
                    call.input().get()
                ),
                Block::Opaque(raw) => raw.get().to_owned(),
            })
        })
        .collect::<Result<Vec<_>, serde_json::Error>>()?
        .join(",");

    Ok(format!("[{blocks}]"))
}

// turns a session's stored entries back into the conversation the model saw, block for block
pub fn restored(entries: &[Entry]) -> Result<Vec<Message>, LlmError> {
    entries.iter().map(restored_message).collect()
}

fn restored_message(entry: &Entry) -> Result<Message, LlmError> {
    let unreadable = |reason: String| LlmError::Unusable { reason };

    if entry.role() == EntryRole::Model {
        let raw = serde_json::from_str::<Vec<Box<RawValue>>>(entry.blocks())
            .map_err(|error| unreadable(format!("a model entry's blocks don't read: {error}")))?;
        return Ok(Message::Model(Reply::restored(raw)?));
    }

    let blocks: Vec<Value> = serde_json::from_str(entry.blocks())
        .map_err(|error| unreadable(format!("an entry's blocks don't read: {error}")))?;

    match entry.role() {
        EntryRole::Model => unreachable!("a model entry was read above"),
        EntryRole::System => {
            let text = joined_text(&blocks);
            match entry.clear_at() {
                Some(ClearAt::NextUserMessage) => Ok(Message::TurnSystem(text)),
                None => Ok(Message::System(text)),
            }
        }
        EntryRole::User => {
            if blocks
                .iter()
                .any(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
            {
                let answers = blocks
                    .iter()
                    .map(|block| {
                        let call_id = block
                            .get("tool_use_id")
                            .and_then(Value::as_str)
                            .ok_or_else(|| unreadable("a tool result names no call".to_owned()))?;
                        let content = block
                            .get("content")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let is_error =
                            block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                        let input = RawValue::from_string("{}".to_owned())
                            .map_err(|error| unreadable(error.to_string()))?;
                        let call = ToolCall::new(call_id, "", input);
                        let outcome = match is_error {
                            true => ToolOutcome::Failed(content),
                            false => ToolOutcome::Done(content),
                        };
                        Ok(ToolAnswer::new(&call, outcome))
                    })
                    .collect::<Result<Vec<_>, LlmError>>()?;
                Ok(Message::Answers(answers))
            } else {
                Ok(Message::User(joined_text(&blocks)))
            }
        }
    }
}

// the words of an entry's text blocks, leaving out calls, thinking and tools' answers
pub fn joined_text(blocks: &[Value]) -> String {
    blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n")
}

// keeps each step of a session's turn as it is taken
pub struct SessionWriter<'a> {
    batches: &'a dyn Batches,
    state: Mutex<WriterState>,
}

struct WriterState {
    session: Session,
    next: EntryNumber,
}

impl<'a> SessionWriter<'a> {
    pub fn new(batches: &'a dyn Batches, session: Session, next: EntryNumber) -> Self {
        Self {
            batches,
            state: Mutex::new(WriterState { session, next }),
        }
    }

    pub async fn session(&self) -> Session {
        self.state.lock().await.session.clone()
    }
}

#[async_trait]
impl Journal for SessionWriter<'_> {
    async fn keep(&self, message: &Message) -> Result<(), JournalError> {
        let (role, clear_at, blocks) = recorded(message)?;
        let mut state = self.state.lock().await;

        let entry = Entry::new(
            state.session.id(),
            state.session.chapter(),
            state.next,
            role,
            &blocks,
        )
        .with_clear_at(clear_at);
        let session = state.session.clone().next_version();

        let mut batch = Batch::new();
        batch.write(Write::Entry(entry));
        batch.write(Write::ChangedSession(session.clone()));
        self.batches.commit(&batch).await.map_err(|error| JournalError::new(&error.to_string()))?;

        state.session = session;
        state.next = state.next.next();

        Ok(())
    }
}
