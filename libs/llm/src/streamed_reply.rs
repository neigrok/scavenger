use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value};

// an answer run away into padding, as ", , , " or "\n\n\n", writes a handful of characters over and over until its last
// token: its last few hundred characters tell it from any answer that says something
const TAIL: usize = 300;
const MOST_KINDS_IN_PADDING: usize = 10;

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("{reason}")]
    BrokenOff { reason: String },
    #[error("{reason}")]
    RanAway { reason: String },
    #[error("the streamed reply does not read: {reason}")]
    Unreadable { reason: String },
}

// a reply as its events come, put together into the message the API answers whole: a call's input stays as the model
// wrote it, key for key, so the talk it goes back in is the same text the cache holds
pub struct StreamedReply {
    message: Map<String, Value>,
    blocks: Vec<WrittenBlock>,
}

impl StreamedReply {
    // gives up on an answer as soon as it runs away, rather than paying for it to its last token
    pub fn read(stream: &mut dyn BufRead) -> Result<String, StreamError> {
        let mut reply = Self {
            message: Map::new(),
            blocks: Vec::new(),
        };
        let mut line = String::new();
        let mut data = String::new();

        loop {
            line.clear();
            let read = stream.read_line(&mut line).map_err(|error| StreamError::BrokenOff {
                reason: format!("the stream broke: {error}"),
            })?;
            if read == 0 {
                return Err(StreamError::BrokenOff {
                    reason: "the stream ended before the reply did".to_owned(),
                });
            }

            // an event is its data lines, up to a blank one; its name and any comment say nothing the data doesn't
            let field = line.trim_end_matches(['\r', '\n']);
            if let Some(more) = field.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(more.strip_prefix(' ').unwrap_or(more));
                continue;
            }
            if !field.is_empty() || data.is_empty() {
                continue;
            }

            let event = std::mem::take(&mut data);
            if let Taken::Last = reply.take(&event)? {
                return reply.message();
            }
        }
    }

    fn take(&mut self, event: &str) -> Result<Taken, StreamError> {
        let unreadable = |error: serde_json::Error| StreamError::Unreadable {
            reason: format!("an event does not read: {error}"),
        };
        let kind: KindIn = serde_json::from_str(event).map_err(unreadable)?;

        match kind.kind.as_str() {
            "message_start" => {
                let started: MessageStartIn = serde_json::from_str(event).map_err(unreadable)?;
                self.message = started.message;
            }
            "content_block_start" => {
                let started: BlockStartIn = serde_json::from_str(event).map_err(unreadable)?;
                if started.index != self.blocks.len() {
                    return Err(StreamError::Unreadable {
                        reason: format!(
                            "block {} began after {} blocks",
                            started.index,
                            self.blocks.len()
                        ),
                    });
                }

                // the model a refusal fell back to carries on from here
                let block = started.content_block;
                let fallen_back_to = match block.get("type").and_then(Value::as_str) {
                    Some("fallback") => block.get("to").and_then(|to| to.get("model")).cloned(),
                    Some(_) | None => None,
                };
                if let Some(model) = fallen_back_to {
                    self.message.insert("model".to_owned(), model);
                }

                self.blocks.push(WrittenBlock::new(block));
            }
            "content_block_delta" => {
                let added: BlockDeltaIn = serde_json::from_str(event).map_err(unreadable)?;
                let Some(block) = self.blocks.get_mut(added.index) else {
                    return Err(StreamError::Unreadable {
                        reason: format!(
                            "a delta came for block {}, which never began",
                            added.index
                        ),
                    });
                };

                block.add(&added.delta)?;
            }
            "message_delta" => {
                let changed: MessageDeltaIn = serde_json::from_str(event).map_err(unreadable)?;
                self.message.extend(changed.delta);

                // the counts are so far, not since the last: a count told again replaces the one before
                let counts = changed.usage.into_iter().filter(|(_, count)| !count.is_null());
                let usage =
                    self.message.entry("usage").or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(usage) = usage {
                    usage.extend(counts);
                }
            }
            "message_stop" => return Ok(Taken::Last),
            "error" => {
                let failed: ErrorEventIn = serde_json::from_str(event).map_err(unreadable)?;

                return Err(StreamError::BrokenOff {
                    reason: format!(
                        "the stream ended in {}: {}",
                        failed.error.kind, failed.error.message
                    ),
                });
            }
            // a ping, a block's end, and a kind of event added later say nothing a reply is put together from
            _ => {}
        }

        Ok(Taken::More)
    }

    // a reply cut at its limit ends in the middle of its last block: a call there keeps the empty input it began with
    fn message(self) -> Result<String, StreamError> {
        let stop = self.message.get("stop_reason").and_then(Value::as_str);
        let is_cut = matches!(stop, Some("max_tokens" | "model_context_window_exceeded"));
        let last = self.blocks.len().saturating_sub(1);
        let blocks = self.blocks.iter().enumerate();
        let content = blocks
            .map(|(index, block)| match is_cut && index == last {
                true => Ok(block.begun()),
                false => block.out(),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut fields = self.message;
        fields.shift_remove("content");

        let message = MessageOut { fields, content };

        serde_json::to_string(&message).map_err(|error| StreamError::Unreadable {
            reason: format!("the reply put together does not write: {error}"),
        })
    }
}

enum Taken {
    More,
    Last,
}

// a block of the reply as its deltas come: what it began with, the text each delta adds to a field of it, the citations,
// and a call's input as written
struct WrittenBlock {
    start: Map<String, Value>,
    texts: BTreeMap<&'static str, String>,
    citations: Vec<Value>,
    input: String,
}

impl WrittenBlock {
    fn new(start: Map<String, Value>) -> Self {
        Self {
            start,
            texts: BTreeMap::new(),
            citations: Vec::new(),
            input: String::new(),
        }
    }

    fn add(&mut self, delta: &RawValue) -> Result<(), StreamError> {
        let unreadable = |error: serde_json::Error| StreamError::Unreadable {
            reason: format!("a delta does not read: {error}"),
        };

        match serde_json::from_str::<DeltaIn>(delta.get()).map_err(unreadable)? {
            DeltaIn::TextDelta { text } => {
                let written = self.texts.entry("text").or_default();
                written.push_str(&text);

                let tail = written.chars().rev().take(TAIL).collect::<Vec<_>>();
                let kinds = tail.iter().collect::<BTreeSet<_>>().len();
                if tail.len() == TAIL && kinds <= MOST_KINDS_IN_PADDING {
                    let length = written.chars().count();
                    return Err(StreamError::RanAway {
                        reason: format!(
                            "the answer ran into padding: the last {TAIL} of its {length} characters are {kinds} \
                             kinds of character over and over"
                        ),
                    });
                }
            }
            DeltaIn::ThinkingDelta { thinking } => {
                self.texts.entry("thinking").or_default().push_str(&thinking);
            }
            DeltaIn::SignatureDelta { signature } => {
                self.texts.entry("signature").or_default().push_str(&signature);
            }
            DeltaIn::InputJsonDelta { partial_json } => self.input.push_str(&partial_json),
            DeltaIn::CitationsDelta { citation } => self.citations.push(citation),
            DeltaIn::Unknown => {
                let kind: KindIn = serde_json::from_str(delta.get()).map_err(unreadable)?;

                return Err(StreamError::Unreadable {
                    reason: format!("a {} delta isn't put together here", kind.kind),
                });
            }
        }

        Ok(())
    }

    // all of it but a call's input
    fn begun(&self) -> BlockOut<'_> {
        let mut fields = self.start.clone();
        for (field, text) in &self.texts {
            fields.insert((*field).to_owned(), Value::from(text.as_str()));
        }
        if !self.citations.is_empty() {
            fields.insert("citations".to_owned(), Value::from(self.citations.clone()));
        }

        BlockOut {
            fields,
            input: None,
        }
    }

    // a call that took no input keeps the empty one it began with
    fn out(&self) -> Result<BlockOut<'_>, StreamError> {
        let begun = self.begun();
        if self.input.is_empty() {
            return Ok(begun);
        }

        let input = serde_json::from_str::<&RawValue>(&self.input).map_err(|error| {
            StreamError::Unreadable {
                reason: format!("a call's input does not read: {error}"),
            }
        })?;
        let mut fields = begun.fields;
        fields.shift_remove("input");

        Ok(BlockOut {
            fields,
            input: Some(input),
        })
    }
}

#[derive(Deserialize)]
struct MessageStartIn {
    message: Map<String, Value>,
}

#[derive(Deserialize)]
struct BlockStartIn {
    index: usize,
    content_block: Map<String, Value>,
}

#[derive(Deserialize)]
struct BlockDeltaIn {
    index: usize,
    delta: Box<RawValue>,
}

#[derive(Deserialize)]
struct MessageDeltaIn {
    delta: Map<String, Value>,
    #[serde(default)]
    usage: Map<String, Value>,
}

#[derive(Deserialize)]
struct ErrorEventIn {
    error: ErrorIn,
}

// a tagged enum reads its fields twice over, which only strings and values survive
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum DeltaIn {
    TextDelta {
        text: String,
    },
    ThinkingDelta {
        thinking: String,
    },
    SignatureDelta {
        signature: String,
    },
    InputJsonDelta {
        partial_json: String,
    },
    CitationsDelta {
        citation: Value,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct ErrorIn {
    #[serde(rename = "type")]
    kind: String,
    message: String,
}

#[derive(Deserialize)]
struct KindIn {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Serialize)]
struct MessageOut<'a> {
    #[serde(flatten)]
    fields: Map<String, Value>,
    content: Vec<BlockOut<'a>>,
}

#[derive(Serialize)]
struct BlockOut<'a> {
    #[serde(flatten)]
    fields: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input: Option<&'a RawValue>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(events: &[&str]) -> Result<String, StreamError> {
        let stream = events.iter().map(|event| format!("event: any\ndata: {event}\n\n"));
        let stream = stream.collect::<String>();

        StreamedReply::read(&mut stream.as_bytes())
    }

    #[test]
    fn a_stream_is_put_together_into_the_message_it_would_have_been_whole_and_a_fallback_names_its_model()
     {
        let message = read(&[
            r#"{"type":"message_start","message":{"id":"m1","type":"message","role":"assistant","model":"claude-opus-5-5","content":[],"stop_reason":null,"usage":{"input_tokens":100,"output_tokens":1}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"s1"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"ping"}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"The blue "}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"citations_delta","citation":{"type":"char_location","cited_text":"Blue sofa"}}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"sofa."}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"fallback","from":{"model":"claude-opus-5-5"},"to":{"model":"claude-opus-5"}}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"content_block_start","index":3,"content_block":{"type":"tool_use","id":"c1","name":"price","input":{}}}"#,
            r#"{"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":""}}"#,
            r#"{"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":"{\"item\": \"Blue sofa\","}}"#,
            r#"{"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":" \"colour\": \"blue\"}"}}"#,
            r#"{"type":"content_block_stop","index":3}"#,
            r#"{"type":"content_block_start","index":4,"content_block":{"type":"tool_use","id":"c2","name":"basket","input":{}}}"#,
            r#"{"type":"content_block_stop","index":4}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"input_tokens":null,"output_tokens":50}}"#,
            r#"{"type":"some_later_event"}"#,
            r#"{"type":"message_stop"}"#,
        ]);

        assert_eq!(
            message.unwrap(),
            r#"{"id":"m1","type":"message","role":"assistant","model":"claude-opus-5","stop_reason":"tool_use","usage":{"input_tokens":100,"output_tokens":50},"stop_sequence":null,"content":[{"type":"thinking","thinking":"","signature":"s1"},{"type":"text","text":"The blue sofa.","citations":[{"type":"char_location","cited_text":"Blue sofa"}]},{"type":"fallback","from":{"model":"claude-opus-5-5"},"to":{"model":"claude-opus-5"}},{"type":"tool_use","id":"c1","name":"price","input":{"item": "Blue sofa", "colour": "blue"}},{"type":"tool_use","id":"c2","name":"basket","input":{}}]}"#
        );
    }

    #[test]
    fn a_reply_cut_in_the_middle_of_a_call_is_put_together_with_that_call_as_it_began() {
        let message = read(&[
            r#"{"type":"message_start","message":{"model":"claude-opus-5-5","content":[]}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"c1","name":"price","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"item\": \"Blue"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
            r#"{"type":"message_stop"}"#,
        ]);

        assert_eq!(
            message.unwrap(),
            r#"{"model":"claude-opus-5-5","stop_reason":"max_tokens","usage":{},"content":[{"type":"tool_use","id":"c1","name":"price","input":{}}]}"#
        );
    }

    #[test]
    fn an_answer_that_runs_into_padding_is_given_up_as_soon_as_it_shows() {
        let padding = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" ,  ,  ,  ,  ,  ,  ,  ,  ,  ,"}}"#;
        let mut events = vec![
            r#"{"type":"message_start","message":{"model":"claude-opus-5-5","content":[]}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"{\"want\":\"infant car seat, any brand, new or used, in the UAE"}}"#,
        ];
        events.extend([padding; 40]);

        let error = read(&events).unwrap_err();

        assert_eq!(
            error.to_string(),
            "the answer ran into padding: the last 300 of its 350 characters are 10 kinds of character over and over"
        );
    }

    #[test]
    fn a_stream_cut_off_or_ended_in_an_error_is_broken_off_and_a_delta_of_an_unknown_kind_unreadable()
     {
        let start =
            r#"{"type":"message_start","message":{"model":"claude-opus-5-5","content":[]}}"#;
        let text =
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;

        let errors = [
            read(&[start, text]),
            read(&[
                start,
                r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
            ]),
            read(&[
                start,
                text,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"compaction_delta","content":"Earlier"}}"#,
            ]),
        ];

        assert_eq!(
            errors.map(|error| match error {
                Ok(message) => format!("ok: {message}"),
                Err(StreamError::BrokenOff { reason }) => format!("broken off: {reason}"),
                Err(StreamError::RanAway { reason }) => format!("ran away: {reason}"),
                Err(StreamError::Unreadable { reason }) => format!("unreadable: {reason}"),
            }),
            [
                "broken off: the stream ended before the reply did",
                "broken off: the stream ended in overloaded_error: Overloaded",
                "unreadable: a compaction_delta delta isn't put together here",
            ]
        );
    }
}
