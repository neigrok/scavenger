use async_trait::async_trait;
use serde_json::{Value, json};

use crate::{Llm, LlmError, Prompt};

const MESSAGES: &str = "https://api.anthropic.com/v1/messages";
const VERSION: &str = "2023-06-01";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    key: String,
    model: String,
    fallback: String,
    effort: String,
    tokens: u32,
}

impl Config {
    pub fn new(key: &str, model: &str, fallback: &str, effort: &str, tokens: u32) -> Self {
        Self {
            key: key.to_owned(),
            model: model.to_owned(),
            fallback: fallback.to_owned(),
            effort: effort.to_owned(),
            tokens,
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

pub struct Claude {
    config: Config,
}

impl Claude {
    pub fn new(config: Config) -> Self {
        Self { config }
    }

    pub fn model_and_effort(&self) -> String {
        format!("{} at {} effort", self.config.model, self.config.effort)
    }

    pub fn body(&self, prompt: &Prompt, model: &str) -> Value {
        json!({
            "model": model,
            "max_tokens": self.config.tokens,
            "output_config": {
                "effort": self.config.effort,
                "format": {
                    "type": "json_schema",
                    "schema": prompt.answer_schema(),
                },
            },
            "system": [
                { "type": "text", "text": prompt.instructions() },
                {
                    "type": "text",
                    "text": prompt.reference(),
                    "cache_control": { "type": "ephemeral" },
                },
            ],
            "messages": [{ "role": "user", "content": prompt.input() }],
        })
    }

    fn ask(&self, model: &str, prompt: &Prompt) -> Result<String, LlmError> {
        let agent = ureq::Agent::config_builder().http_status_as_error(false).build().new_agent();
        let mut response = agent
            .post(MESSAGES)
            .header("x-api-key", &self.config.key)
            .header("anthropic-version", VERSION)
            .send_json(self.body(prompt, model))
            .map_err(|error| LlmError::Unavailable {
                reason: error.to_string(),
            })?;

        let status = response.status();
        let text = response.body_mut().read_to_string().map_err(|error| LlmError::Unavailable {
            reason: error.to_string(),
        })?;

        // the API words its own refusal of a request: a bad key, a bad schema, an overload
        if status.as_u16() >= 400 {
            return Err(LlmError::Unavailable {
                reason: format!("{model} answered {status}: {text}"),
            });
        }

        let answered: Value = serde_json::from_str(&text).map_err(|error| LlmError::Unusable {
            reason: format!("the answer is not JSON: {error}"),
        })?;

        answer(&answered)
    }
}

#[async_trait]
impl Llm for Claude {
    async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError> {
        let config = self.config.clone();
        let prompt = prompt.clone();

        tokio::task::spawn_blocking(move || {
            let claude = Claude::new(config);
            let model = claude.config.model.clone();

            match claude.ask(&model, &prompt) {
                Err(LlmError::Declined { .. }) => claude.ask(&claude.config.fallback, &prompt),
                other => other,
            }
        })
        .await
        .map_err(|error| LlmError::Unavailable {
            reason: error.to_string(),
        })?
    }
}

pub fn answer(answered: &Value) -> Result<String, LlmError> {
    match answered["stop_reason"].as_str() {
        Some("refusal") => {
            return Err(LlmError::Declined {
                explanation: answered.to_string(),
            });
        }
        Some("max_tokens") => {
            return Err(LlmError::Unusable {
                reason: "the answer was cut short".to_owned(),
            });
        }
        _ => {}
    }

    let Some(blocks) = answered["content"].as_array() else {
        return Err(LlmError::Unusable {
            reason: format!("no content in {answered}"),
        });
    };

    let text = blocks
        .iter()
        .filter(|block| block["type"].as_str() == Some("text"))
        .filter_map(|block| block["text"].as_str())
        .collect::<String>();

    if text.is_empty() {
        return Err(LlmError::Unusable {
            reason: "no text in the answer".to_owned(),
        });
    }

    Ok(text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn prompt() -> Prompt {
        Prompt::new(
            "read the order".to_owned(),
            "the catalogue".to_owned(),
            "{\"want\":\"a Camry\"}".to_owned(),
            json!({ "type": "object" }),
        )
    }

    fn claude() -> Claude {
        Claude::new(Config::new(
            "key",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "high",
            8000,
        ))
    }

    #[test]
    fn the_reference_is_the_part_a_provider_can_cache() {
        let body = claude().body(&prompt(), "claude-opus-5-5");
        let system = body["system"].as_array().unwrap();

        assert_eq!(system[0]["text"], "read the order");
        assert_eq!(system[1]["cache_control"]["type"], "ephemeral");
        assert_eq!(system[1]["text"], "the catalogue");
        assert_eq!(body["messages"][0]["content"], "{\"want\":\"a Camry\"}");
        assert_eq!(
            body["output_config"]["format"]["schema"],
            json!({ "type": "object" })
        );
    }

    #[test]
    fn a_refusal_is_declined_and_a_cut_answer_is_unusable() {
        let refused = json!({ "stop_reason": "refusal", "content": [] });
        let cut = json!({ "stop_reason": "max_tokens", "content": [] });

        assert!(matches!(answer(&refused), Err(LlmError::Declined { .. })));
        assert!(matches!(answer(&cut), Err(LlmError::Unusable { .. })));
    }

    #[test]
    fn the_text_blocks_are_the_answer() {
        let answered = json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "{\"outcome\":\"search\"}" }],
        });

        assert_eq!(answer(&answered).unwrap(), "{\"outcome\":\"search\"}");
    }
}
