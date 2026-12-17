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
        Self::with_wait(key, api, Duration::from_secs(5), Duration::from_secs(120))
    }

    pub fn with_wait(key: String, api: Arc<dyn Api>, interval: Duration, budget: Duration) -> Self {
        Self {
            key,
            api,
            interval,
            budget,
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use web::client::{Method, Response};

    use super::*;

    // 2captcha in memory: a task is taken, and its answer is ready on the next ask
    struct FakeApi {
        asked: tokio::sync::Mutex<Vec<(Method, String)>>,
    }

    impl FakeApi {
        fn new() -> Self {
            Self {
                asked: tokio::sync::Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl Api for FakeApi {
        async fn send(&self, request: Request) -> Result<Response, ClientError> {
            self.asked.lock().await.push((request.method(), request.url().to_owned()));

            let answer = match request.method() {
                Method::Post => r#"{"status":1,"request":"84723224904"}"#,
                Method::Get => r#"{"status":1,"request":"w9h5k"}"#,
            };

            Ok(Response::new(
                200,
                "application/json",
                answer.as_bytes().to_vec(),
            ))
        }
    }

    #[tokio::test]
    async fn a_picture_goes_as_base64_and_its_text_comes_back_after_waiting() {
        let api = Arc::new(FakeApi::new());
        let solver = TwoCaptcha::with_wait(
            "key".to_owned(),
            api.clone(),
            Duration::from_millis(1),
            Duration::from_secs(1),
        );

        let answer = solver.image(b"a captcha").await.unwrap();
        let asked = api.asked.lock().await.clone();

        assert_eq!(answer, "w9h5k");
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].0, Method::Post);
        assert_eq!(asked[0].1, "https://2captcha.com/in.php");
        assert!(asked[1].1.starts_with("https://2captcha.com/res.php?"));
    }
}
