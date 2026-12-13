pub mod claude;

use async_trait::async_trait;
use serde_json::Value;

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
