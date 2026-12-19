use std::collections::HashMap;
use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, mpsc, oneshot};
use tracing::warn;
use uuid::Uuid;

use crate::{Command, Operator, OperatorError, Question, Said};

// the operator as the maintenance service keeps their chat: a service tells and asks over HTTP, and listens for
// what the operator says to it
pub struct MaintenanceOperator {
    address: String,
    token: String,
    http: reqwest::Client,
    // the commands the service answers, each with what it does
    commands: Vec<(String, String)>,
    waiting: Mutex<HashMap<String, oneshot::Sender<String>>>,
}

#[derive(Serialize)]
struct NoteOut<'a> {
    text: &'a str,
}

#[derive(Serialize)]
struct CodeOut<'a> {
    link: &'a str,
    caption: &'a str,
}

#[derive(Serialize)]
struct QuestionOut<'a> {
    text: &'a str,
    choices: &'a [String],
    secret: bool,
}

impl<'a> From<&'a Question> for QuestionOut<'a> {
    fn from(question: &'a Question) -> Self {
        Self {
            text: question.text(),
            choices: question.choices(),
            secret: question.is_secret(),
        }
    }
}

#[derive(Serialize)]
struct CommandOut<'a> {
    name: &'a str,
    about: &'a str,
}

#[derive(Serialize)]
struct CommandsOut<'a> {
    commands: Vec<CommandOut<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum WhatIn {
    Answer { key: String, answer: String },
    Command { name: String, words: String },
}

#[derive(Deserialize)]
struct SaidIn {
    id: String,
    #[serde(flatten)]
    what: WhatIn,
}

#[derive(Deserialize)]
struct SaidListIn {
    said: Vec<SaidIn>,
}

#[derive(Deserialize)]
struct RefusalIn {
    message: String,
}

impl MaintenanceOperator {
    const WAIT: Duration = Duration::from_secs(30);
    // maintenance unreachable, it is asked again after this
    const PAUSE: Duration = Duration::from_secs(5);

    pub fn new(address: &str, token: &str) -> Result<Self, OperatorError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(Self::WAIT + Duration::from_secs(15))
            .build()
            .map_err(|error| OperatorError::Unreachable {
                address: address.to_owned(),
                reason: reason(&error),
            })?;

        Ok(Self {
            address: address.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            http,
            commands: Vec::new(),
            waiting: Mutex::new(HashMap::new()),
        })
    }

    pub fn with_commands(self, commands: &[(&str, &str)]) -> Self {
        let commands =
            commands.iter().map(|(name, about)| ((*name).to_owned(), (*about).to_owned()));

        Self {
            commands: commands.collect(),
            ..self
        }
    }

    // listens for good: an answer goes to the question waiting for it, and the rest to `said`; each is forgotten in
    // maintenance once it is taken here
    pub async fn listen(&self, said: mpsc::Sender<Said>) {
        self.name_commands().await;

        loop {
            let read = self.request(Method::GET, "/said").query(&[("wait", Self::WAIT.as_secs())]);
            let waiting = match self.read::<SaidListIn>("read what the operator said", read).await {
                Ok(waiting) => waiting.said,
                Err(error) => {
                    warn!(%error, "what the operator said can't be read yet");
                    tokio::time::sleep(Self::PAUSE).await;
                    continue;
                }
            };

            for each in waiting {
                let unawaited = match each.what {
                    WhatIn::Answer { key, answer } => {
                        match self.waiting.lock().await.remove(&key) {
                            Some(asker) => {
                                if asker.send(answer).is_err() {
                                    warn!("a question was given up before its answer came");
                                }
                                None
                            }
                            None => Some(Said::Answer { key, answer }),
                        }
                    }
                    WhatIn::Command { name, words } => {
                        Some(Said::Command(Command::new(&name, &words)))
                    }
                };

                if let Some(unawaited) = unawaited
                    && said.send(unawaited).await.is_err()
                {
                    return;
                }

                let forget = self.request(Method::DELETE, &format!("/said/{}", each.id));
                if let Err(error) = self.send("forget what the operator said", forget).await {
                    warn!(%error, "what the operator said isn't forgotten, and will come again");
                }
            }
        }
    }

    // a name another service holds is refused for good; maintenance unreachable, it is tried again
    async fn name_commands(&self) {
        let commands = self.commands.iter().map(|(name, about)| CommandOut { name, about });
        let named = CommandsOut {
            commands: commands.collect(),
        };

        loop {
            let put = self.request(Method::PUT, "/commands").json(&named);

            match self.send("name the service's commands", put).await {
                Ok(_) => return,
                Err(error @ OperatorError::Refused { .. }) => {
                    warn!(%error, "the service's commands aren't the operator's to give");
                    return;
                }
                Err(error @ (OperatorError::Unreachable { .. } | OperatorError::Gone)) => {
                    warn!(%error, "the service's commands can't be named yet");
                    tokio::time::sleep(Self::PAUSE).await;
                }
            }
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, format!("{}{path}", self.address)).bearer_auth(&self.token)
    }

    async fn send(&self, doing: &str, request: RequestBuilder) -> Result<Response, OperatorError> {
        let response = request.send().await.map_err(|error| OperatorError::Unreachable {
            address: self.address.clone(),
            reason: reason(&error),
        })?;

        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }

        let message = match response.json::<RefusalIn>().await {
            Ok(refusal) => refusal.message,
            Err(_) => format!("it answered {status}"),
        };

        Err(OperatorError::Refused {
            doing: doing.to_owned(),
            message,
        })
    }

    async fn read<In: DeserializeOwned>(
        &self,
        doing: &str,
        request: RequestBuilder,
    ) -> Result<In, OperatorError> {
        let response = self.send(doing, request).await?;

        response.json().await.map_err(|error| OperatorError::Refused {
            doing: doing.to_owned(),
            message: format!("its answer doesn't read: {}", reason(&error)),
        })
    }
}

#[async_trait]
impl Operator for MaintenanceOperator {
    async fn tell(&self, text: &str) -> Result<(), OperatorError> {
        let post = self.request(Method::POST, "/notes").json(&NoteOut { text });
        self.send("tell the operator", post).await?;

        Ok(())
    }

    async fn show_code(&self, link: &str, caption: &str) -> Result<(), OperatorError> {
        let post = self.request(Method::POST, "/codes").json(&CodeOut { link, caption });
        self.send("show the operator a code", post).await?;

        Ok(())
    }

    // each asking is a question of its own, so an answer never goes to a question asked after it
    async fn ask(&self, question: &Question) -> Result<String, OperatorError> {
        let key = format!("asked-{}", Uuid::new_v4());
        let (answer, answered) = oneshot::channel();
        self.waiting.lock().await.insert(key.clone(), answer);

        let put = self
            .request(Method::PUT, &format!("/questions/{key}"))
            .json(&QuestionOut::from(question));
        if let Err(error) = self.send("ask the operator", put).await {
            self.waiting.lock().await.remove(&key);

            return Err(error);
        }

        answered.await.map_err(|_| OperatorError::Gone)
    }

    async fn put(&self, key: &str, question: &Question) -> Result<(), OperatorError> {
        let put = self
            .request(Method::PUT, &format!("/questions/{key}"))
            .json(&QuestionOut::from(question));
        self.send("ask the operator", put).await?;

        Ok(())
    }
}

fn reason(error: &reqwest::Error) -> String {
    let mut reason = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        reason.push_str(": ");
        reason.push_str(&cause.to_string());
        source = cause.source();
    }

    reason
}
