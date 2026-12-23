use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::solver::{Solver, SolverError, Token, Wall};

// 2Captcha's workers answer an AWS WAF wall with a voucher, which AWS trades for the token the site asks for
// (https://2captcha.com/api-docs/amazon-aws-waf-captcha)
pub struct TwoCaptcha {
    account: Arc<Account>,
}

struct Account {
    key: String,
    api: String,
    user_agent: String,
    // 2Captcha asks to be asked again no sooner than this
    interval: Duration,
    budget: Duration,
}

// createTask and getTaskResult answer alike: a task, or how it is going, or why not
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReplyIn {
    error_id: i64,
    error_code: Option<String>,
    error_description: Option<String>,
    task_id: Option<u64>,
    status: Option<String>,
    solution: Option<VoucherIn>,
}

#[derive(Deserialize)]
struct VoucherIn {
    captcha_voucher: String,
    existing_token: String,
}

#[derive(Deserialize)]
struct RedeemedIn {
    token: String,
}

impl TwoCaptcha {
    pub const API: &str = "https://api.2captcha.com";

    pub fn new(
        key: &str,
        api: &str,
        user_agent: &str,
        interval: Duration,
        budget: Duration,
    ) -> Self {
        Self {
            account: Arc::new(Account {
                key: key.to_owned(),
                api: api.trim_end_matches('/').to_owned(),
                user_agent: user_agent.to_owned(),
                interval,
                budget,
            }),
        }
    }
}

#[async_trait]
impl Solver for TwoCaptcha {
    async fn token(&self, wall: &Wall) -> Result<Token, SolverError> {
        let account = Arc::clone(&self.account);
        let wall = wall.clone();

        let solved = tokio::task::spawn_blocking(move || account.solve(&wall)).await;

        solved.map_err(|error| SolverError::Unreachable {
            reason: error.to_string(),
        })?
    }
}

impl Account {
    fn solve(&self, wall: &Wall) -> Result<Token, SolverError> {
        let mut task = json!({
            "type": "AmazonTaskProxyless",
            "websiteURL": wall.url(),
            "websiteKey": wall.key(),
            "iv": wall.iv(),
            "context": wall.context(),
            "challengeScript": wall.challenge_script(),
            "userAgent": self.user_agent,
        });

        if let Some(captcha_script) = wall.captcha_script() {
            task["captchaScript"] = json!(captcha_script);
        }

        let created = self.post::<ReplyIn>(
            "/createTask",
            &json!({ "clientKey": self.key, "task": task }),
        )?;
        let task_id = created.accepted()?.task_id.ok_or_else(|| SolverError::Unreachable {
            reason: "2Captcha took the task without naming it".to_owned(),
        })?;

        let deadline = Instant::now() + self.budget;
        let voucher = loop {
            if Instant::now() >= deadline {
                return Err(SolverError::TimedOut {
                    seconds: self.budget.as_secs(),
                });
            }

            std::thread::sleep(self.interval);

            let asked = json!({ "clientKey": self.key, "taskId": task_id });
            let result = self.post::<ReplyIn>("/getTaskResult", &asked)?.accepted()?;

            match (result.status.as_deref(), result.solution) {
                (Some("ready"), Some(voucher)) => break voucher,
                (Some("ready"), None) => {
                    return Err(SolverError::Declined {
                        reason: "2Captcha was ready with no voucher".to_owned(),
                    });
                }
                (Some(_) | None, _) => continue,
            }
        };

        // the voucher goes to AWS as the wall's own script sends it: plain text, from the site it guards
        let voucher_url = wall.voucher_url();
        let unredeemed = |reason: String| SolverError::Unredeemed {
            url: voucher_url.clone(),
            reason,
        };

        let body = json!({
            "captcha_voucher": voucher.captcha_voucher,
            "existing_token": voucher.existing_token,
        });

        let mut response = ureq::post(&voucher_url)
            .header("content-type", "text/plain;charset=UTF-8")
            .header("origin", wall.origin())
            .header("referer", format!("{}/", wall.origin()))
            .header("user-agent", &self.user_agent)
            .send(body.to_string())
            .map_err(|error| unredeemed(error.to_string()))?;

        let text =
            response.body_mut().read_to_string().map_err(|error| unredeemed(error.to_string()))?;
        let redeemed = serde_json::from_str::<RedeemedIn>(&text)
            .map_err(|error| unredeemed(format!("its answer {text} doesn't read: {error}")))?;

        Ok(Token::new("aws-waf-token", &redeemed.token))
    }

    fn post<In: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<In, SolverError> {
        let url = format!("{}{path}", self.api);
        let unreachable = |reason: String| SolverError::Unreachable {
            reason: format!("{url}: {reason}"),
        };

        let mut response = ureq::post(&url)
            .header("content-type", "application/json")
            .send_json(body)
            .map_err(|error| unreachable(error.to_string()))?;
        let text =
            response.body_mut().read_to_string().map_err(|error| unreachable(error.to_string()))?;

        serde_json::from_str(&text)
            .map_err(|error| unreachable(format!("{text} doesn't read: {error}")))
    }
}

impl ReplyIn {
    // a reply with an error names it, as 2Captcha codes and words it
    fn accepted(self) -> Result<Self, SolverError> {
        if self.error_id == 0 {
            return Ok(self);
        }

        Err(SolverError::Declined {
            reason: format!(
                "{}: {}",
                self.error_code.as_deref().unwrap_or("an error without a code"),
                self.error_description.as_deref().unwrap_or("no description")
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use web::client::Document;

    use super::*;

    // a server that answers each request with the next of its replies, and keeps what it was asked
    async fn serve(replies: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);

        tokio::spawn(async move {
            for reply in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let read = stream.read(&mut buffer).await.unwrap();
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    let Some(end) = text.find("\r\n\r\n") else {
                        continue;
                    };
                    let length = text
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase().strip_prefix("content-length: ").map(str::to_owned)
                        })
                        .map_or(0, |length| length.trim().parse::<usize>().unwrap());
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&request).to_string();
                let first = text.lines().next().unwrap().to_owned();
                let body = text.split_once("\r\n\r\n").unwrap().1;
                let body = serde_json::from_str::<Value>(body).unwrap();
                kept.lock().unwrap().push(format!("{first} {body}"));

                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });

        (address, asked)
    }

    #[tokio::test]
    async fn a_wall_is_answered_by_a_task_asked_after_until_ready_and_its_voucher_traded_for_the_token()
     {
        let (address, asked) = serve(vec![
            r#"{"errorId":0,"taskId":101}"#,
            r#"{"errorId":0,"status":"processing"}"#,
            r#"{"errorId":0,"status":"ready","solution":{"captcha_voucher":"Big voucher","existing_token":"Old token"},"cost":"0.00145"}"#,
            r#"{"token":"New token"}"#,
        ])
        .await;
        let html = format!(
            r#"<script>window.gokuProps = {{"key":"Big key","iv":"Big iv","context":"Big context"}};</script>
               <script src="{address}/a1/b2/challenge.js"></script>"#
        );
        let page = Document::new("https://example.com/cars".to_owned(), 405, html);
        let wall = Wall::read(&page).unwrap();
        let solver = TwoCaptcha::new(
            "Test key",
            &address,
            "Test agent",
            Duration::from_millis(10),
            Duration::from_secs(5),
        );

        let token = solver.token(&wall).await.unwrap();

        assert_eq!(token, Token::new("aws-waf-token", "New token"));
        assert_eq!(
            asked.lock().unwrap().clone(),
            [
                format!(
                    r#"POST /createTask HTTP/1.1 {{"clientKey":"Test key","task":{{"type":"AmazonTaskProxyless","websiteURL":"https://example.com/cars","websiteKey":"Big key","iv":"Big iv","context":"Big context","challengeScript":"{address}/a1/b2/challenge.js","userAgent":"Test agent"}}}}"#
                ),
                r#"POST /getTaskResult HTTP/1.1 {"clientKey":"Test key","taskId":101}"#.to_owned(),
                r#"POST /getTaskResult HTTP/1.1 {"clientKey":"Test key","taskId":101}"#.to_owned(),
                r#"POST /a1/b2/voucher HTTP/1.1 {"captcha_voucher":"Big voucher","existing_token":"Old token"}"#.to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn a_task_2captcha_turns_down_says_why_in_its_words() {
        let (address, _) =
            serve(vec![r#"{"errorId":10,"errorCode":"ERROR_ZERO_BALANCE","errorDescription":"Your bid is too low"}"#])
                .await;
        let html = format!(
            r#"<script>window.gokuProps = {{"key":"k","iv":"i","context":"c"}};</script><script src="{address}/challenge.js"></script>"#
        );
        let wall =
            Wall::read(&Document::new("https://example.com/".to_owned(), 405, html)).unwrap();
        let solver = TwoCaptcha::new(
            "Test key",
            &address,
            "Test agent",
            Duration::from_millis(10),
            Duration::from_secs(5),
        );

        let error = solver.token(&wall).await.unwrap_err();

        assert_eq!(
            error.to_string(),
            "the solver turned the captcha down: ERROR_ZERO_BALANCE: Your bid is too low"
        );
    }
}
