use std::time::Duration;

use reqwest::multipart::{Form, Part};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

use crate::bot_call::BotCall;
use crate::error::Error;
use crate::update::Update;

const ANSWER: Duration = Duration::from_secs(30);

// Telegram's word on a call, to be passed back as it is
pub struct Answer {
    status: StatusCode,
    body: Value,
}

impl Answer {
    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn body(&self) -> &Value {
        &self.body
    }
}

// the one bot all the shoppers talk through
pub struct Telegram {
    client: Client,
    api: String,
    token: String,
}

impl Telegram {
    pub fn new(api: &str, token: &str) -> Self {
        Self {
            client: Client::new(),
            api: api.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
        }
    }

    pub async fn updates_after(
        &self,
        taken: Option<i64>,
        wait: Duration,
    ) -> Result<Vec<Update>, Error> {
        let parameters = json!({
            "offset": taken.map_or(0, |taken| taken + 1),
            "timeout": wait.as_secs(),
            "allowed_updates": ["message", "callback_query", "my_chat_member"],
        });
        let asked = self.client.post(self.url("getUpdates")).json(&parameters);
        let answer = Self::answered(asked.timeout(wait + ANSWER)).await?;

        let Some(updates) = answer.body["result"].as_array() else {
            let why = answer.body["description"].as_str().unwrap_or("it gives no updates");
            return Err(Error::Telegram(why.to_owned()));
        };

        updates.iter().cloned().map(Update::new).collect()
    }

    pub async fn send(&self, call: &BotCall) -> Result<Answer, Error> {
        let posted = self.client.post(self.url(call.method())).timeout(ANSWER);
        if call.uploads().is_empty() {
            return Self::answered(posted.json(call.parameters())).await;
        }

        let mut form = Form::new();
        for (name, value) in call.parameters() {
            let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            form = form.text(name.clone(), text);
        }
        for upload in call.uploads() {
            let part = Part::stream(upload.bytes.clone())
                .file_name(upload.file_name.clone())
                .mime_str(&upload.media_type)
                .map_err(|error| Error::Telegram(error.to_string()))?;
            form = form.part(upload.field.clone(), part);
        }

        Self::answered(posted.multipart(form)).await
    }

    fn url(&self, method: &str) -> String {
        format!("{}/bot{}/{method}", self.api, self.token)
    }

    // the token is in the address, which an error would name
    async fn answered(request: reqwest::RequestBuilder) -> Result<Answer, Error> {
        let unreachable =
            |error: reqwest::Error| Error::Unreachable(error.without_url().to_string());
        let response = request.send().await.map_err(unreachable)?;
        let status = response.status();
        let body = response.json().await.map_err(unreachable)?;

        Ok(Answer { status, body })
    }
}
