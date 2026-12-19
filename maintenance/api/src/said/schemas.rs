use std::time::Duration;

use maintenance_actions::repositories::Page;
use maintenance_domain::said::{Said, What};
use serde::{Deserialize, Serialize};

use crate::api_error::{ApiError, ErrorCode};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaidQueryIn {
    pub offset: Option<u32>,
    pub limit: Option<u32>,
    // seconds to wait for something to be said when nothing is yet
    pub wait: Option<u64>,
}

impl SaidQueryIn {
    const LIMIT: u32 = 50;
    const MOST: u32 = 100;
    const LONGEST_WAIT: u64 = 30;

    pub fn page(&self) -> Result<Page, ApiError> {
        let limit = self.limit.unwrap_or(Self::LIMIT);
        if !(1..=Self::MOST).contains(&limit) {
            return Err(ApiError::new(
                ErrorCode::BadRequest,
                format!("limit is 1 to {}, and it is {limit}", Self::MOST),
            ));
        }

        Ok(Page::new(self.offset.unwrap_or(0), limit))
    }

    pub fn wait(&self) -> Result<Duration, ApiError> {
        let wait = self.wait.unwrap_or(0);
        if wait > Self::LONGEST_WAIT {
            return Err(ApiError::new(
                ErrorCode::BadRequest,
                format!(
                    "wait is 0 to {} seconds, and it is {wait}",
                    Self::LONGEST_WAIT
                ),
            ));
        }

        Ok(Duration::from_secs(wait))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WhatOut {
    Answer { key: String, answer: String },
    Command { name: String, words: String },
}

#[derive(Serialize)]
pub struct SaidOut {
    id: String,
    #[serde(flatten)]
    what: WhatOut,
}

#[derive(Serialize)]
pub struct SaidListOut {
    said: Vec<SaidOut>,
}

impl From<&Said> for SaidOut {
    fn from(said: &Said) -> Self {
        let what = match said.what() {
            What::Answer { key, answer } => WhatOut::Answer {
                key: key.as_str().to_owned(),
                answer: answer.clone(),
            },
            What::Command { name, words } => WhatOut::Command {
                name: name.as_str().to_owned(),
                words: words.clone(),
            },
        };

        Self {
            id: said.id().uuid().to_string(),
            what,
        }
    }
}

impl From<Vec<Said>> for SaidListOut {
    fn from(said: Vec<Said>) -> Self {
        Self {
            said: said.iter().map(SaidOut::from).collect(),
        }
    }
}
