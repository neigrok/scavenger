pub mod claude;
pub mod conversation;
#[cfg(feature = "sqlite")]
pub mod remembered_answers;
pub mod remembering;
pub mod streamed_reply;
pub mod web;

use async_trait::async_trait;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    instructions: String,
    reference: String,
    input: String,
    answer_schema: Value,
}

impl Prompt {
    pub fn new(
        instructions: String,
        reference: String,
        input: String,
        answer_schema: Value,
    ) -> Self {
        Self {
            instructions,
            reference,
            input,
            answer_schema,
        }
    }

    pub fn instructions(&self) -> &str {
        &self.instructions
    }

    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub fn input(&self) -> &str {
        &self.input
    }

    pub fn answer_schema(&self) -> &Value {
        &self.answer_schema
    }

    pub fn digest(&self) -> PromptDigest {
        let schema = self.answer_schema.to_string();
        let mut sha256 = Sha256::new();

        for part in [&self.instructions, &self.reference, &self.input, &schema] {
            sha256.update((part.len() as u64).to_le_bytes());
            sha256.update(part.as_bytes());
        }

        let hex = sha256.finalize().iter().map(|byte| format!("{byte:02x}")).collect();

        PromptDigest(hex)
    }
}

// a prompt's sha256, over every part of it: two prompts that differ anywhere differ here
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PromptDigest(String);

impl PromptDigest {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("the model could not be reached: {reason}")]
    Unavailable { reason: String },
    #[error("the model declined: {explanation}")]
    Declined { explanation: String },
    #[error("the model's answer is unusable: {reason}")]
    Unusable { reason: String },
}

#[async_trait]
pub trait Llm: Send + Sync {
    async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_digest_tells_apart_prompts_whose_text_moved_between_parts() {
        let schema = json!({ "type": "object" });
        let asked = Prompt::new(
            "read the order".to_owned(),
            "the emirates".to_owned(),
            "a sofa".to_owned(),
            schema.clone(),
        );
        let moved = Prompt::new(
            "read the order the emirates".to_owned(),
            String::new(),
            "a sofa".to_owned(),
            schema,
        );

        assert_eq!(asked.digest(), asked.clone().digest());
        assert_ne!(asked.digest(), moved.digest());
    }
}
