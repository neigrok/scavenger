use std::time::Duration;

use async_trait::async_trait;
use ureq::Agent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    url: String,
    html: String,
}

impl Document {
    pub fn new(url: String, html: String) -> Self {
        Self { url, html }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn html(&self) -> &str {
        &self.html
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Challenge,
    Captcha,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Page(Document),
    Blocked(Action),
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub outcome: Outcome,
    pub set_cookies: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Ask {
    pub url: String,
    pub user_agent: String,
    pub cookie: Option<String>,
}

#[async_trait]
pub trait Road: Send + Sync {
    async fn get(&self, ask: Ask) -> Result<Reply, ClientError>;
}

pub struct Client {
    agent: Agent,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("carswitch.com did not answer {url}: {reason}")]
    Unreachable { url: String, reason: String },
    #[error("carswitch.com answered {url} with {code}")]
    Status { url: String, code: u16 },
}

impl Client {
    pub fn new(timeout: Duration) -> Self {
        let config = Agent::config_builder()
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .build();

        Self {
            agent: config.new_agent(),
        }
    }
}

#[async_trait]
impl Road for Client {
    async fn get(&self, ask: Ask) -> Result<Reply, ClientError> {
        let agent = self.agent.clone();
        let url = ask.url.clone();

        tokio::task::spawn_blocking(move || fetch(&agent, &ask)).await.map_err(|error| {
            ClientError::Unreachable {
                url,
                reason: error.to_string(),
            }
        })?
    }
}

fn fetch(agent: &Agent, ask: &Ask) -> Result<Reply, ClientError> {
    let mut request = agent
        .get(&ask.url)
        .header("user-agent", &ask.user_agent)
        .header(
            "accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("accept-language", "en-US,en;q=0.9");

    if let Some(cookie) = &ask.cookie {
        request = request.header("cookie", cookie);
    }

    let mut response = request.call().map_err(|error| ClientError::Unreachable {
        url: ask.url.clone(),
        reason: error.to_string(),
    })?;

    let code = response.status().as_u16();
    let action = response
        .headers()
        .get("x-amzn-waf-action")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    let set_cookies = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect();

    let outcome = match action.as_deref() {
        Some("captcha") => Outcome::Blocked(Action::Captcha),
        Some(_) => Outcome::Blocked(Action::Challenge),
        None if code == 202 => Outcome::Blocked(Action::Challenge),
        None if (300..400).contains(&code) || code == 404 => Outcome::Gone,
        None if code == 200 => {
            let html =
                response.body_mut().read_to_string().map_err(|error| ClientError::Unreachable {
                    url: ask.url.clone(),
                    reason: error.to_string(),
                })?;

            Outcome::Page(Document::new(ask.url.clone(), html))
        }
        None => {
            return Err(ClientError::Status {
                url: ask.url.clone(),
                code,
            });
        }
    };

    Ok(Reply {
        outcome,
        set_cookies,
    })
}
