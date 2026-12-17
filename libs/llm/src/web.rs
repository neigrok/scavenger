use std::collections::BTreeSet;

use async_trait::async_trait;

use crate::{LlmError, Prompt};

// an answer made from the open web, with the address of every page its searches brought
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAnswer {
    text: String,
    pages: BTreeSet<String>,
}

impl WebAnswer {
    pub fn new(text: &str, pages: BTreeSet<String>) -> Self {
        Self {
            text: text.to_owned(),
            pages,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn pages(&self) -> &BTreeSet<String> {
        &self.pages
    }
}

// a model that searches the open web, so many times at most, before it answers
#[async_trait]
pub trait WebLlm: Send + Sync {
    async fn answer_from_web(
        &self,
        prompt: &Prompt,
        most_searches: usize,
    ) -> Result<WebAnswer, LlmError>;
}
