use maintenance_domain::question::{Form, Question, QuestionState};
use serde::{Deserialize, Serialize};

use crate::api_error::{ApiError, ErrorCode};
use crate::notes::schemas::fitting;

// answered in words unless it names choices; only words can be secret
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionIn {
    pub text: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub secret: bool,
}

impl QuestionIn {
    pub fn form(&self) -> Result<Form, ApiError> {
        fitting("text", &self.text, 3000)?;

        if self.choices.is_empty() {
            return Ok(Form::Written {
                secret: self.secret,
            });
        }

        if self.secret {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                "a question answered by a choice can't be secret: the choice shows on its button"
                    .to_owned(),
            ));
        }

        if self.choices.len() > 8 {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!(
                    "a question has 1 to 8 choices, and this one {}",
                    self.choices.len()
                ),
            ));
        }

        for choice in &self.choices {
            fitting("a choice", choice, 60)?;
        }

        Ok(Form::Chosen {
            choices: self.choices.clone(),
        })
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionStateOut {
    Open,
    Answered,
}

#[derive(Debug, Serialize)]
pub struct QuestionOut {
    key: String,
    state: QuestionStateOut,
}

impl From<Question> for QuestionOut {
    fn from(question: Question) -> Self {
        let state = match question.state() {
            QuestionState::Open => QuestionStateOut::Open,
            QuestionState::Answered => QuestionStateOut::Answered,
        };

        Self {
            key: question.key().as_str().to_owned(),
            state,
        }
    }
}
