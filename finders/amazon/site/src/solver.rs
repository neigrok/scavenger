use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::Engine;
use serde_json::Value;
use url::form_urlencoded;
use web::client::{Api, ClientError, Request};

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

// 2captcha takes its key in the address asked, so an error never carries that address
impl From<ClientError> for SolverError {
    fn from(error: ClientError) -> Self {
        match error {
            ClientError::Unreachable { reason, .. } => SolverError::Unreachable { reason },
            ClientError::Status { code, .. } => SolverError::Unreachable {
                reason: format!("2captcha answered with {code}"),
            },
        }
    }
}

#[async_trait]
pub trait Solver: Send + Sync {
    async fn image(&self, image: &[u8]) -> Result<String, SolverError>;
}

pub struct NoSolver;

#[async_trait]
impl Solver for NoSolver {
    async fn image(&self, _image: &[u8]) -> Result<String, SolverError> {
        Err(SolverError::Unconfigured)
    }
}

pub struct TwoCaptcha {
    key: String,
    api: Arc<dyn Api>,
    interval: Duration,
    budget: Duration,
}

const CAPTCHA: &str = "https://2captcha.com";

impl TwoCaptcha {
    pub fn new(key: String, api: Arc<dyn Api>) -> Self {
        Self {
            key,
            api,
            interval: Duration::from_secs(5),
            budget: Duration::from_secs(120),
        }
    }
}

#[async_trait]
impl Solver for TwoCaptcha {
    async fn image(&self, image: &[u8]) -> Result<String, SolverError> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(image);
        let body = {
            let mut form = form_urlencoded::Serializer::new(String::new());

            form.append_pair("method", "base64");
            form.append_pair("key", &self.key);
            form.append_pair("body", &encoded);
            form.append_pair("json", "1");

            form.finish()
        };

        let request = Request::post(&format!("{CAPTCHA}/in.php"), body)
            .with_header("content-type", "application/x-www-form-urlencoded");

        let response = self.api.send(request).await?;
        let created: Value =
            serde_json::from_slice(response.body()).map_err(|error| SolverError::Unreachable {
                reason: error.to_string(),
            })?;

        if created["status"].as_i64() != Some(1) {
            return Err(SolverError::Declined {
                reason: created.to_string(),
            });
        }

        let id = created["request"].as_str().ok_or_else(|| SolverError::Unreachable {
            reason: created.to_string(),
        })?;

        let deadline = Instant::now() + self.budget;

        loop {
            if Instant::now() >= deadline {
                return Err(SolverError::TimedOut {
                    seconds: self.budget.as_secs(),
                });
            }

            tokio::time::sleep(self.interval).await;

            let url = {
                let mut query = form_urlencoded::Serializer::new(String::new());

                query.append_pair("key", &self.key);
                query.append_pair("action", "get");
                query.append_pair("id", id);
                query.append_pair("json", "1");

                format!("{CAPTCHA}/res.php?{}", query.finish())
            };
            let response = self.api.send(Request::get(&url)).await?;
            let answered: Value = serde_json::from_slice(response.body()).map_err(|error| {
                SolverError::Unreachable {
                    reason: error.to_string(),
                }
            })?;

            match answered["status"].as_i64() {
                Some(1) => {
                    let text =
                        answered["request"].as_str().ok_or_else(|| SolverError::Declined {
                            reason: answered.to_string(),
                        })?;

                    return Ok(text.to_owned());
                }
                Some(0) if answered["request"].as_str() == Some("CAPCHA_NOT_READY") => continue,
                _ => {
                    return Err(SolverError::Declined {
                        reason: answered.to_string(),
                    });
                }
            }
        }
    }
}
