use llm::LlmError;
use llm::conversation::{Message, Reply, ToolAnswer, ToolCall, ToolOutcome};
use serde_json::Value;
use serde_json::value::RawValue;
use shopper_domain::entry::{ClearAt, Entry, EntryRole};

// turns a session's stored entries back into the conversation the model saw, block for block
pub fn messages(entries: &[Entry]) -> Result<Vec<Message>, LlmError> {
    entries.iter().map(message).collect()
}

fn message(entry: &Entry) -> Result<Message, LlmError> {
    let unreadable = |reason: String| LlmError::Unusable { reason };

    if entry.role() == EntryRole::Model {
        let raw = serde_json::from_str::<Vec<Box<RawValue>>>(entry.blocks())
            .map_err(|error| unreadable(format!("a model entry's blocks don't read: {error}")))?;
        let reply = Reply::read_content(raw, false)?;
        return Ok(Message::Model(reply));
    }

    let blocks: Vec<Value> = serde_json::from_str(entry.blocks())
        .map_err(|error| unreadable(format!("an entry's blocks don't read: {error}")))?;

    match entry.role() {
        EntryRole::Model => unreachable!("a model entry was read above"),
        EntryRole::System => {
            let text = text_of(&blocks);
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
                Ok(Message::User(text_of(&blocks)))
            }
        }
    }
}

pub fn is_tool_results(entry: &Entry) -> bool {
    if entry.role() != EntryRole::User {
        return false;
    }

    let Ok(blocks) = serde_json::from_str::<Vec<Value>>(entry.blocks()) else {
        return false;
    };

    blocks.iter().any(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
}

// the words in an entry: its text blocks, ignoring calls, thinking and server tool results
pub fn entry_words(entry: &Entry) -> String {
    let Ok(blocks) = serde_json::from_str::<Vec<Value>>(entry.blocks()) else {
        return String::new();
    };
    if is_tool_results(entry) {
        return String::new();
    }

    text_of(&blocks)
}

fn text_of(blocks: &[Value]) -> String {
    blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n")
}
