use std::collections::VecDeque;

use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::{Operator, OperatorError, Question};

// an operator who answers from a script, and keeps everything they were told, shown and asked
#[derive(Default)]
pub struct FakeOperator {
    pub told: Mutex<Vec<String>>,
    pub codes: Mutex<Vec<String>>,
    pub asked: Mutex<Vec<Question>>,
    pub put: Mutex<Vec<(String, Question)>>,
    pub answers: Mutex<VecDeque<String>>,
}

impl FakeOperator {
    pub fn answering(answers: &[&str]) -> Self {
        Self {
            answers: Mutex::new(answers.iter().map(|answer| (*answer).to_owned()).collect()),
            ..Self::default()
        }
    }
}

#[async_trait]
impl Operator for FakeOperator {
    async fn tell(&self, text: &str) -> Result<(), OperatorError> {
        self.told.lock().await.push(text.to_owned());

        Ok(())
    }

    async fn show_code(&self, link: &str, _caption: &str) -> Result<(), OperatorError> {
        self.codes.lock().await.push(link.to_owned());

        Ok(())
    }

    async fn ask(&self, question: &Question) -> Result<String, OperatorError> {
        self.asked.lock().await.push(question.clone());

        self.answers.lock().await.pop_front().ok_or(OperatorError::Gone)
    }

    async fn put(&self, key: &str, question: &Question) -> Result<(), OperatorError> {
        self.put.lock().await.push((key.to_owned(), question.clone()));

        Ok(())
    }
}
