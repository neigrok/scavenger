use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    name: String,
    value: String,
}

impl Token {
    pub fn new(name: &str, value: &str) -> Self {
        Self {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SolverError {
    #[error("no solver is configured, so a captcha cannot be answered")]
    Unconfigured,
    #[error("the solver did not answer: {reason}")]
    Unreachable { reason: String },
    #[error("the solver turned the captcha down: {reason}")]
    Declined { reason: String },
    #[error("the solver did not answer within {seconds} s")]
    TimedOut { seconds: u64 },
}

#[async_trait]
pub trait Solver: Send + Sync {
    async fn token(&self, url: &str) -> Result<Token, SolverError>;
}

pub struct NoSolver;

#[async_trait]
impl Solver for NoSolver {
    async fn token(&self, _url: &str) -> Result<Token, SolverError> {
        Err(SolverError::Unconfigured)
    }
}

pub struct CapSolver {
    key: String,
    interval: Duration,
    budget: Duration,
}

const CAPSOLVER: &str = "https://api.capsolver.com";

impl CapSolver {
    pub fn new(key: String, interval: Duration, budget: Duration) -> Self {
        Self {
            key,
            interval,
            budget,
        }
    }

    pub fn from_key(key: String) -> Self {
        Self::new(key, Duration::from_secs(3), Duration::from_secs(120))
    }
}

#[async_trait]
impl Solver for CapSolver {
    async fn token(&self, url: &str) -> Result<Token, SolverError> {
        let key = self.key.clone();
        let interval = self.interval;
        let budget = self.budget;
        let url = url.to_owned();

        tokio::task::spawn_blocking(move || solve(&key, &url, interval, budget)).await.map_err(
            |error| SolverError::Unreachable {
                reason: error.to_string(),
            },
        )?
    }
}

fn solve(key: &str, url: &str, interval: Duration, budget: Duration) -> Result<Token, SolverError> {
    let created = post(
        "/createTask",
        &json!({
            "clientKey": key,
            "task": { "type": "AntiAwsWafTask", "websiteURL": url },
        }),
    )?;

    let task_id = created["taskId"]
        .as_str()
        .ok_or_else(|| SolverError::Unreachable {
            reason: format!("no task id in {created}"),
        })?
        .to_owned();

    let deadline = Instant::now() + budget;

    loop {
        if Instant::now() >= deadline {
            return Err(SolverError::TimedOut {
                seconds: budget.as_secs(),
            });
        }

        std::thread::sleep(interval);

        let answered = post(
            "/getTaskResult",
            &json!({ "clientKey": key, "taskId": task_id }),
        )?;

        match answered["status"].as_str() {
            Some("ready") => {
                let cookie = answered["solution"]["cookie"].as_str().ok_or_else(|| {
                    SolverError::Declined {
                        reason: format!("no cookie in {answered}"),
                    }
                })?;

                let (name, value) =
                    cookie.split_once('=').ok_or_else(|| SolverError::Declined {
                        reason: format!("no cookie pair in {cookie}"),
                    })?;

                return Ok(Token::new(name, value));
            }
            Some("failed") => {
                return Err(SolverError::Declined {
                    reason: answered.to_string(),
                });
            }
            _ => continue,
        }
    }
}

fn post(path: &str, body: &Value) -> Result<Value, SolverError> {
    let url = format!("{CAPSOLVER}{path}");

    let mut response = ureq::post(&url)
        .header("content-type", "application/json")
        .send_json(body)
        .map_err(|error| SolverError::Unreachable {
            reason: format!("{url}: {error}"),
        })?;

    let text = response.body_mut().read_to_string().map_err(|error| SolverError::Unreachable {
        reason: format!("{url}: {error}"),
    })?;

    serde_json::from_str(&text).map_err(|error| SolverError::Unreachable {
        reason: format!("{url} answered {text}: {error}"),
    })
}
