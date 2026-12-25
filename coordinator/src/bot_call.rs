use bytes::Bytes;
use serde_json::{Map, Value, json};

use crate::shoppers::Shopper;

// what Telegram takes at most, in the UTF-16 units it counts by
const LONGEST_TEXT: usize = 4096;
const LONGEST_CAPTION: usize = 1024;
const LONGEST_NOTICE: usize = 200;

// a file sent beside a call, under the name a parameter refers to it by
#[derive(Clone, Debug, PartialEq)]
pub struct Upload {
    pub field: String,
    pub file_name: String,
    pub media_type: String,
    pub bytes: Bytes,
}

// a call to the Bot API as a shopper makes it
#[derive(Clone, Debug, PartialEq)]
pub struct BotCall {
    method: String,
    parameters: Map<String, Value>,
    uploads: Vec<Upload>,
}

// a call that would say something the person couldn't tell whose it is
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Unmarkable {
    #[error("the coordinator doesn't pass on {0}")]
    Method(String),
    #[error("{0} says nothing that can be marked")]
    Nothing(String),
}

impl BotCall {
    pub fn new(method: &str, parameters: Map<String, Value>, uploads: Vec<Upload>) -> Self {
        Self {
            method: method.to_owned(),
            parameters,
            uploads,
        }
    }

    pub fn method(&self) -> &str {
        &self.method
    }

    pub fn parameters(&self) -> &Map<String, Value> {
        &self.parameters
    }

    pub fn uploads(&self) -> &[Upload] {
        &self.uploads
    }

    // the call with what it says opening with its shopper's mark. A bot has one reaction to a message, which can't say
    // whose it is and would replace another shopper's, so a reaction goes out as a marked reply
    pub fn marked(self, shopper: &Shopper) -> Result<Self, Unmarkable> {
        let mark = shopper.mark();
        let nothing = Unmarkable::Nothing(self.method.clone());
        let mut parameters = self.parameters;

        match self.method.as_str() {
            "sendMessage" | "sendRichMessage" | "editMessageText" => {
                if let Some(Value::Array(blocks)) =
                    parameters.get_mut("rich_message").and_then(|message| message.get_mut("blocks"))
                {
                    Self::mark_blocks(blocks, &mark);
                } else if let Some(Value::String(text)) = parameters.get_mut("text") {
                    *text = Self::opened(&mark, text, LONGEST_TEXT);
                } else {
                    return Err(nothing);
                }
            }
            "sendPhoto" => {
                let caption = parameters.get("caption").and_then(Value::as_str).unwrap_or_default();
                let caption = Self::opened(&mark, caption, LONGEST_CAPTION);
                parameters.insert("caption".to_owned(), json!(caption));
            }
            "sendMediaGroup" => {
                let first = parameters.get_mut("media").and_then(|media| media.get_mut(0));
                let Some(Value::Object(first)) = first else {
                    return Err(nothing);
                };
                let caption = first.get("caption").and_then(Value::as_str).unwrap_or_default();
                let caption = Self::opened(&mark, caption, LONGEST_CAPTION);
                first.insert("caption".to_owned(), json!(caption));
            }
            "setMessageReaction" => {
                let emoji = parameters.get("reaction").and_then(|given| given[0]["emoji"].as_str());
                let Some(emoji) = emoji else {
                    return Err(nothing);
                };
                let reply = json!({
                    "chat_id": parameters.get("chat_id"),
                    "text": format!("{mark} {emoji}"),
                    "reply_parameters": { "message_id": parameters.get("message_id") },
                    "disable_notification": true,
                });
                let Value::Object(parameters) = reply else {
                    return Err(nothing);
                };

                return Ok(Self::new("sendMessage", parameters, Vec::new()));
            }
            "answerCallbackQuery" => {
                if let Some(Value::String(text)) = parameters.get_mut("text") {
                    *text = Self::opened(&mark, text, LONGEST_NOTICE);
                }
            }
            "editMessageReplyMarkup" | "deleteMessage" | "leaveChat" => {}
            _ => return Err(Unmarkable::Method(self.method)),
        }

        Ok(Self { parameters, ..self })
    }

    // a shopper fills a message to the brim without knowing of the mark, so its end gives way
    fn opened(mark: &str, text: &str, longest: usize) -> String {
        let mut units = 0;
        let marked = format!("{mark} {text}");
        let kept = marked.chars().take_while(|letter| {
            units += letter.len_utf16();
            units <= longest
        });

        kept.collect::<String>().trim_end().to_owned()
    }

    // the mark opens the first words of a page, which may stand under a photo
    fn mark_blocks(blocks: &mut Vec<Value>, mark: &str) {
        let opening = blocks.iter_mut().find(|block| block["type"] != "photo");
        let is_worded = |block: &Value| {
            matches!(
                block["type"].as_str(),
                Some("heading" | "paragraph" | "footer")
            )
        };

        match opening {
            Some(block) if is_worded(block) => {
                let marked = match block["text"].take() {
                    Value::String(text) => json!(format!("{mark} {text}")),
                    Value::Array(mut spans) => {
                        spans.insert(0, json!(format!("{mark} ")));
                        Value::Array(spans)
                    }
                    other
                    @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_)) => {
                        json!([format!("{mark} "), other])
                    }
                };
                block["text"] = marked;
            }
            Some(_) | None => blocks.insert(0, json!({ "type": "paragraph", "text": mark })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_a_shopper_says_opens_with_its_letter_and_what_cannot_is_not_passed_on() {
        let shopper = Shopper::new("a", "1:secret");
        let photo = json!({"type": "photo"});
        let list = json!({"type": "list", "items": []});
        let calls = [
            ("sendMessage", json!({"text": "Hello"})),
            (
                "sendRichMessage",
                json!({"rich_message": {"blocks": [photo, {"type": "heading", "text": "Big sofa"}]}}),
            ),
            (
                "editMessageText",
                json!({"rich_message": {"blocks": [{"type": "paragraph", "text": [{"type": "bold", "text": "Take"}]}]}}),
            ),
            (
                "sendRichMessage",
                json!({"rich_message": {"blocks": [list]}}),
            ),
            ("sendPhoto", json!({"caption": ""})),
            (
                "sendMediaGroup",
                json!({"media": [{"type": "photo"}, {"type": "photo"}]}),
            ),
            (
                "setMessageReaction",
                json!({"chat_id": 100, "message_id": 4, "reaction": [{"type": "emoji", "emoji": "👍"}]}),
            ),
            ("answerCallbackQuery", json!({"text": "Stopped"})),
            ("answerCallbackQuery", json!({"text": "👍".repeat(100)})),
            ("deleteMessage", json!({"message_id": 4})),
            ("sendDice", json!({})),
            ("sendMessage", json!({})),
        ];

        let marked = calls.map(|(method, parameters)| {
            let parameters = parameters.as_object().unwrap().clone();
            match BotCall::new(method, parameters, Vec::new()).marked(&shopper) {
                Ok(call) => format!("{} {}", call.method(), json!(call.parameters())),
                Err(why) => why.to_string(),
            }
        });

        assert_eq!(
            marked,
            [
                r#"sendMessage {"text":"(a) Hello"}"#,
                r#"sendRichMessage {"rich_message":{"blocks":[{"type":"photo"},{"type":"heading","text":"(a) Big sofa"}]}}"#,
                r#"editMessageText {"rich_message":{"blocks":[{"type":"paragraph","text":["(a) ",{"type":"bold","text":"Take"}]}]}}"#,
                r#"sendRichMessage {"rich_message":{"blocks":[{"type":"paragraph","text":"(a)"},{"type":"list","items":[]}]}}"#,
                r#"sendPhoto {"caption":"(a)"}"#,
                r#"sendMediaGroup {"media":[{"type":"photo","caption":"(a)"},{"type":"photo"}]}"#,
                r#"sendMessage {"chat_id":100,"text":"(a) 👍","reply_parameters":{"message_id":4},"disable_notification":true}"#,
                r#"answerCallbackQuery {"text":"(a) Stopped"}"#,
                &format!(
                    r#"answerCallbackQuery {{"text":"(a) {}"}}"#,
                    "👍".repeat(98)
                ),
                r#"deleteMessage {"message_id":4}"#,
                "the coordinator doesn't pass on sendDice",
                "sendMessage says nothing that can be marked",
            ]
        );
    }
}
