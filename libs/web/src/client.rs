use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use ureq::Agent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    url: String,
    status: u16,
    html: String,
}

impl Document {
    pub fn new(url: String, status: u16, html: String) -> Self {
        Self { url, status, html }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn html(&self) -> &str {
        &self.html
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    media_type: String,
    bytes: Vec<u8>,
}

impl Image {
    pub fn new(media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            media_type: media_type.to_owned(),
            bytes,
        }
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

// what a firewall answered with instead of the page: a challenge a browser's script clears, or a captcha, drawn on a page
// of its own that holds what answers it
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Challenge,
    Captcha(Document),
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

    async fn post(&self, ask: Ask, body: String, content_type: &str) -> Result<Reply, ClientError>;
}

#[async_trait]
pub trait Files: Send + Sync {
    async fn fetch(&self, url: &str) -> Result<Image, ClientError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

impl Request {
    pub fn get(url: &str) -> Self {
        Self {
            method: Method::Get,
            url: url.to_owned(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn post(url: &str, body: String) -> Self {
        Self {
            method: Method::Post,
            url: url.to_owned(),
            headers: Vec::new(),
            body: Some(body),
        }
    }

    pub fn with_header(self, name: &str, value: &str) -> Self {
        let mut headers = self.headers;

        headers.push((name.to_owned(), value.to_owned()));

        Self { headers, ..self }
    }

    pub fn method(&self) -> Method {
        self.method
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    pub fn body(&self) -> Option<&str> {
        self.body.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    status: u16,
    media_type: String,
    body: Vec<u8>,
    set_cookies: Vec<String>,
}

impl Response {
    pub fn new(status: u16, media_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            media_type: media_type.to_owned(),
            body,
            set_cookies: Vec::new(),
        }
    }

    pub fn with_set_cookies(self, set_cookies: Vec<String>) -> Self {
        Self {
            set_cookies,
            ..self
        }
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn body(&self) -> &[u8] {
        &self.body
    }

    // a road that keeps a session hands its cookies back with the answer
    pub fn set_cookies(&self) -> &[String] {
        &self.set_cookies
    }
}

#[async_trait]
pub trait Api: Send + Sync {
    async fn send(&self, request: Request) -> Result<Response, ClientError>;
}

pub struct Client {
    agent: Agent,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("{url} did not answer: {reason}")]
    Unreachable { url: String, reason: String },
    #[error("{url} answered with {code}")]
    Status { url: String, code: u16 },
}

impl ClientError {
    // an error may say only that it failed, and leave why to its causes
    pub fn unreachable(url: &str, error: &dyn Error) -> Self {
        let mut reason = error.to_string();
        let mut cause = error.source();

        while let Some(error) = cause {
            let said = error.to_string();

            if !reason.contains(&said) {
                reason = format!("{reason}: {said}");
            }

            cause = error.source();
        }

        ClientError::Unreachable {
            url: url.to_owned(),
            reason,
        }
    }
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

    async fn post(&self, ask: Ask, body: String, content_type: &str) -> Result<Reply, ClientError> {
        let agent = self.agent.clone();
        let url = ask.url.clone();
        let content_type = content_type.to_owned();

        tokio::task::spawn_blocking(move || post(&agent, &ask, &body, &content_type))
            .await
            .map_err(|error| ClientError::Unreachable {
                url,
                reason: error.to_string(),
            })?
    }
}

#[async_trait]
impl Files for Client {
    async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
        let agent = self.agent.clone();
        let url = url.to_owned();
        let asked = url.clone();

        tokio::task::spawn_blocking(move || fetch_image(&agent, &url)).await.map_err(|error| {
            ClientError::Unreachable {
                url: asked,
                reason: error.to_string(),
            }
        })?
    }
}

#[async_trait]
impl Api for Client {
    async fn send(&self, request: Request) -> Result<Response, ClientError> {
        let agent = self.agent.clone();
        let asked = request.url().to_owned();

        tokio::task::spawn_blocking(move || send_request(&agent, &request)).await.map_err(
            |error| ClientError::Unreachable {
                url: asked,
                reason: error.to_string(),
            },
        )?
    }
}

fn send_request(agent: &Agent, request: &Request) -> Result<Response, ClientError> {
    let url = request.url().to_owned();

    let mut response = match request.method() {
        Method::Get => {
            let mut builder = agent.get(&url);

            for (name, value) in request.headers() {
                builder = builder.header(name, value);
            }

            builder.call()
        }
        Method::Post => {
            let mut builder = agent.post(&url);

            for (name, value) in request.headers() {
                builder = builder.header(name, value);
            }

            builder.send(request.body().unwrap_or_default())
        }
    }
    .map_err(|error| ClientError::Unreachable {
        url: url.clone(),
        reason: error.to_string(),
    })?;

    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let set_cookies = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect();
    let body = response.body_mut().read_to_vec().map_err(|error| ClientError::Unreachable {
        url: url.clone(),
        reason: error.to_string(),
    })?;

    Ok(Response::new(status, &media_type, body).with_set_cookies(set_cookies))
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
        Some("captcha") => {
            let html =
                response.body_mut().read_to_string().map_err(|error| ClientError::Unreachable {
                    url: ask.url.clone(),
                    reason: error.to_string(),
                })?;

            Outcome::Blocked(Action::Captcha(Document::new(ask.url.clone(), code, html)))
        }
        Some(_) => Outcome::Blocked(Action::Challenge),
        None if code == 202 => Outcome::Blocked(Action::Challenge),
        None if (300..400).contains(&code) || code == 404 => Outcome::Gone,
        None if code == 200 => {
            let html =
                response.body_mut().read_to_string().map_err(|error| ClientError::Unreachable {
                    url: ask.url.clone(),
                    reason: error.to_string(),
                })?;

            Outcome::Page(Document::new(ask.url.clone(), code, html))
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

fn post(agent: &Agent, ask: &Ask, body: &str, content_type: &str) -> Result<Reply, ClientError> {
    let mut request = agent
        .post(&ask.url)
        .header("user-agent", &ask.user_agent)
        .header("content-type", content_type)
        .header("accept", "application/json,text/html;q=0.9,*/*;q=0.8")
        .header("accept-language", "en-US,en;q=0.9");

    if let Some(cookie) = &ask.cookie {
        request = request.header("cookie", cookie);
    }

    let mut response = request.send(body).map_err(|error| ClientError::Unreachable {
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
        Some("captcha") => {
            let html =
                response.body_mut().read_to_string().map_err(|error| ClientError::Unreachable {
                    url: ask.url.clone(),
                    reason: error.to_string(),
                })?;

            Outcome::Blocked(Action::Captcha(Document::new(ask.url.clone(), code, html)))
        }
        Some(_) => Outcome::Blocked(Action::Challenge),
        None if code == 202 => Outcome::Blocked(Action::Challenge),
        None if (300..400).contains(&code) || code == 404 => Outcome::Gone,
        None if code == 200 => {
            let html =
                response.body_mut().read_to_string().map_err(|error| ClientError::Unreachable {
                    url: ask.url.clone(),
                    reason: error.to_string(),
                })?;

            Outcome::Page(Document::new(ask.url.clone(), code, html))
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

fn fetch_image(agent: &Agent, url: &str) -> Result<Image, ClientError> {
    let mut response =
        agent.get(url).header("accept", "image/*,*/*;q=0.8").call().map_err(|error| {
            ClientError::Unreachable {
                url: url.to_owned(),
                reason: error.to_string(),
            }
        })?;

    let code = response.status().as_u16();

    if code != 200 {
        return Err(ClientError::Status {
            url: url.to_owned(),
            code,
        });
    }

    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or(value).trim())
        .unwrap_or("application/octet-stream")
        .to_owned();

    let bytes = response.body_mut().read_to_vec().map_err(|error| ClientError::Unreachable {
        url: url.to_owned(),
        reason: error.to_string(),
    })?;

    Ok(Image::new(&media_type, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, thiserror::Error)]
    #[error("the stream was reset")]
    struct Reset;

    #[derive(Debug, thiserror::Error)]
    #[error("http2 error: {0}")]
    struct Http2(#[source] Reset);

    #[derive(Debug, thiserror::Error)]
    #[error("error sending request")]
    struct Sending(#[source] Http2);

    #[test]
    fn a_site_that_did_not_answer_is_told_of_with_every_cause_once() {
        let error = ClientError::unreachable("https://example.com", &Sending(Http2(Reset)));

        assert_eq!(
            error.to_string(),
            "https://example.com did not answer: error sending request: http2 error: the stream was reset"
        );
    }
}
