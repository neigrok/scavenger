use std::fmt::Display;

use async_trait::async_trait;
use tracing::{info, warn};

use crate::{Llm, LlmError, Prompt, PromptDigest};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct MemoryError {
    reason: String,
}

impl MemoryError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// one model's answers that read, each by the prompt that asked for it
#[async_trait]
pub trait Memory: Send + Sync {
    async fn recall(&self, prompt: &PromptDigest) -> Result<Option<String>, MemoryError>;

    async fn remember(&self, prompt: &PromptDigest, answer: &str) -> Result<(), MemoryError>;
}

// what its caller makes of a model's answer: only an answer that reads is remembered
pub trait AnswerReader: Sync {
    type Reading: Send;
    type Error: Display;

    fn read_answer(&self, answer: &str) -> Result<Self::Reading, Self::Error>;
}

#[derive(Debug)]
pub enum ReadError<E> {
    Model(LlmError),
    Answer(E),
}

// a model asked each prompt once while its answer reads: an order run again unchanged costs no call
pub struct Remembering {
    llm: Box<dyn Llm>,
    memory: Box<dyn Memory>,
}

impl Remembering {
    pub fn new(llm: Box<dyn Llm>, memory: Box<dyn Memory>) -> Self {
        Self { llm, memory }
    }

    pub async fn read<R: AnswerReader>(
        &self,
        prompt: &Prompt,
        reader: &R,
    ) -> Result<R::Reading, ReadError<R::Error>> {
        let digest = prompt.digest();

        let remembered = self.memory.recall(&digest).await.unwrap_or_else(|error| {
            warn!(%error, "the answers remembered can't be read, so the model is asked");
            None
        });
        if let Some(answer) = remembered {
            match reader.read_answer(&answer) {
                Ok(reading) => {
                    info!(
                        prompt = digest.as_str(),
                        "the model answered this prompt before, so it isn't asked again"
                    );
                    return Ok(reading);
                }
                Err(error) => warn!(
                    %error,
                    prompt = digest.as_str(),
                    "the answer remembered no longer reads, so the model is asked again"
                ),
            }
        }

        let answer = self.llm.answer(prompt).await.map_err(ReadError::Model)?;
        let reading = reader.read_answer(&answer).map_err(ReadError::Answer)?;

        if let Err(error) = self.memory.remember(&digest, &answer).await {
            warn!(%error, "the answer can't be remembered, so the model will be asked again");
        }

        Ok(reading)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;

    struct ScriptedModel {
        answers: Arc<Mutex<VecDeque<&'static str>>>,
    }

    #[async_trait]
    impl Llm for ScriptedModel {
        async fn answer(&self, _prompt: &Prompt) -> Result<String, LlmError> {
            let answer = self.answers.lock().unwrap().pop_front().unwrap();

            Ok(answer.to_owned())
        }
    }

    struct HeldMemory {
        answers: Mutex<HashMap<PromptDigest, String>>,
    }

    #[async_trait]
    impl Memory for HeldMemory {
        async fn recall(&self, prompt: &PromptDigest) -> Result<Option<String>, MemoryError> {
            Ok(self.answers.lock().unwrap().get(prompt).cloned())
        }

        async fn remember(&self, prompt: &PromptDigest, answer: &str) -> Result<(), MemoryError> {
            self.answers.lock().unwrap().insert(prompt.clone(), answer.to_owned());

            Ok(())
        }
    }

    struct BrokenMemory;

    #[async_trait]
    impl Memory for BrokenMemory {
        async fn recall(&self, _prompt: &PromptDigest) -> Result<Option<String>, MemoryError> {
            Err(MemoryError::new("the disk is gone"))
        }

        async fn remember(&self, _prompt: &PromptDigest, _answer: &str) -> Result<(), MemoryError> {
            Err(MemoryError::new("the disk is gone"))
        }
    }

    struct Seats;

    impl AnswerReader for Seats {
        type Reading = u32;
        type Error = String;

        fn read_answer(&self, answer: &str) -> Result<u32, String> {
            answer.parse().map_err(|_| format!("{answer:?} is not a number of seats"))
        }
    }

    fn sofa() -> Prompt {
        Prompt::new(
            "count the seats".to_owned(),
            "furniture".to_owned(),
            "a corner sofa".to_owned(),
            json!({ "type": "object" }),
        )
    }

    fn model(answers: &Arc<Mutex<VecDeque<&'static str>>>, memory: Box<dyn Memory>) -> Remembering {
        Remembering::new(
            Box::new(ScriptedModel {
                answers: Arc::clone(answers),
            }),
            memory,
        )
    }

    fn readings(read: &[Result<u32, ReadError<String>>]) -> Vec<String> {
        read.iter()
            .map(|reading| match reading {
                Ok(seats) => format!("{seats} seats"),
                Err(ReadError::Answer(reason)) => reason.clone(),
                Err(ReadError::Model(error)) => error.to_string(),
            })
            .collect()
    }

    #[tokio::test]
    async fn a_prompt_is_answered_from_memory_once_an_answer_to_it_read() {
        let answers = Arc::new(Mutex::new(VecDeque::from(["garbled", "5", "6"])));
        let memory = HeldMemory {
            answers: Mutex::new(HashMap::new()),
        };
        let model = model(&answers, Box::new(memory));

        let mut read = Vec::new();
        for _ in 0..3 {
            read.push(model.read(&sofa(), &Seats).await);
        }

        assert_eq!(
            readings(&read),
            ["\"garbled\" is not a number of seats", "5 seats", "5 seats"]
        );
        assert_eq!(*answers.lock().unwrap(), ["6"]);
    }

    #[tokio::test]
    async fn a_remembered_answer_that_no_longer_reads_is_asked_again_and_replaced() {
        let memory = HeldMemory {
            answers: Mutex::new(HashMap::from([(sofa().digest(), "five".to_owned())])),
        };
        let answers = Arc::new(Mutex::new(VecDeque::from(["5", "6"])));
        let model = model(&answers, Box::new(memory));

        let mut read = Vec::new();
        for _ in 0..2 {
            read.push(model.read(&sofa(), &Seats).await);
        }

        assert_eq!(readings(&read), ["5 seats", "5 seats"]);
        assert_eq!(*answers.lock().unwrap(), ["6"]);
    }

    #[tokio::test]
    async fn a_memory_that_fails_costs_a_model_call_never_an_answer() {
        let answers = Arc::new(Mutex::new(VecDeque::from(["5", "6"])));
        let model = model(&answers, Box::new(BrokenMemory));

        let mut read = Vec::new();
        for _ in 0..2 {
            read.push(model.read(&sofa(), &Seats).await);
        }

        assert_eq!(readings(&read), ["5 seats", "6 seats"]);
    }
}
