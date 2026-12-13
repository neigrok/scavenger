use std::io::Cursor;
use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, oneshot};
use tracing::warn;
use ureq::Agent;
use ureq::unversioned::multipart::{Form, Part};

use crate::{Operator, OperatorError, Question};

const API: &str = "https://api.telegram.org";
// Telegram takes up to 4096 characters a message
const LONGEST_MESSAGE: usize = 4000;

#[derive(Clone, Debug)]
pub struct Config {
    pub token: String,
    pub chat: i64,
}

// the operator's private chat with a bot of their own, over Telegram's Bot API
pub struct TelegramBot {
    agent: Agent,
    config: Config,
    asking: Mutex<()>,
    waiting: Mutex<Option<oneshot::Sender<Said>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    id: i64,
    name: String,
}

impl Chat {
    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

struct Said {
    message: i64,
    text: String,
}

#[derive(Deserialize)]
struct AnswerIn<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct UpdateIn {
    update_id: i64,
    message: Option<MessageIn>,
}

#[derive(Deserialize)]
struct MessageIn {
    message_id: i64,
    chat: ChatIn,
    text: Option<String>,
}

#[derive(Deserialize)]
struct ChatIn {
    id: i64,
    title: Option<String>,
    first_name: Option<String>,
    username: Option<String>,
}

impl From<ChatIn> for Chat {
    fn from(chat: ChatIn) -> Self {
        let name = chat
            .title
            .or(chat.first_name)
            .or(chat.username)
            .unwrap_or_else(|| "a chat without a name".to_owned());

        Self { id: chat.id, name }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Free,
    // the operator's app opens a reply to the message, so the answer is told from other messages
    Forced,
}

#[derive(Serialize)]
struct MessageOut {
    chat_id: i64,
    text: String,
    link_preview_options: LinkPreviewOut,
    // Telegram refuses a null markup: a message that asks for no reply leaves it out
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_markup: Option<ForceReplyOut>,
}

#[derive(Serialize)]
struct LinkPreviewOut {
    is_disabled: bool,
}

#[derive(Serialize)]
struct ForceReplyOut {
    force_reply: bool,
}

impl MessageOut {
    fn new(chat: i64, text: &str, reply: Reply) -> Self {
        let text = match text.char_indices().nth(LONGEST_MESSAGE) {
            Some((cut, _)) => format!("{}…", &text[..cut]),
            None => text.to_owned(),
        };
        let reply_markup = match reply {
            Reply::Free => None,
            Reply::Forced => Some(ForceReplyOut { force_reply: true }),
        };

        Self {
            chat_id: chat,
            text,
            link_preview_options: LinkPreviewOut { is_disabled: true },
            reply_markup,
        }
    }
}

enum Body {
    Json(Value),
    Photo { png: Vec<u8>, caption: String },
}

impl TelegramBot {
    pub fn new(config: Config) -> Self {
        // getUpdates holds a request for 30 s
        let agent = Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent();

        Self {
            agent,
            config,
            asking: Mutex::new(()),
            waiting: Mutex::new(None),
        }
    }

    // reads the operator's chat for good: a reply goes to the question waiting for it, anything else to `said`
    pub async fn listen(&self, said: mpsc::Sender<String>) {
        // what was written while nobody listened is passed over: a question still open is asked again
        let backlog = self.updates(-1, 0).await.unwrap_or_default();
        let mut offset = backlog.last().map_or(0, |update| update.update_id + 1);

        loop {
            let updates = match self.updates(offset, 30).await {
                Ok(updates) => updates,
                Err(error) => {
                    warn!(%error, "the bot can't read its chat yet");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };

            for update in updates {
                offset = update.update_id + 1;

                let Some(message) = update.message else {
                    continue;
                };

                if message.chat.id != self.config.chat {
                    warn!(
                        chat = message.chat.id,
                        "a chat other than the operator's wrote to the bot"
                    );
                    continue;
                }

                let Some(text) = message.text else {
                    continue;
                };

                let waiting = self.waiting.lock().await.take();

                match waiting {
                    Some(question) => {
                        if question
                            .send(Said {
                                message: message.message_id,
                                text,
                            })
                            .is_err()
                        {
                            warn!("an answer came for a question nobody waits on anymore");
                        }
                    }
                    // the bot never waits on its listener: a question's answer must get through meanwhile
                    None => match said.try_send(text) {
                        Ok(()) => {}
                        Err(mpsc::error::TrySendError::Full(text)) => {
                            warn!(
                                text,
                                "the finder is busy, so a message to it is passed over"
                            );
                        }
                        Err(mpsc::error::TrySendError::Closed(_)) => return,
                    },
                }
            }
        }
    }

    // the chats that wrote to the bot lately: how the operator learns their own chat's id
    pub async fn chats(&self) -> Result<Vec<Chat>, OperatorError> {
        let mut chats = Vec::<Chat>::new();

        for update in self.updates(0, 0).await? {
            let Some(message) = update.message else {
                continue;
            };

            let chat = Chat::from(message.chat);

            if !chats.contains(&chat) {
                chats.push(chat);
            }
        }

        Ok(chats)
    }

    async fn updates(&self, offset: i64, timeout: u32) -> Result<Vec<UpdateIn>, OperatorError> {
        let body = json!({
            "offset": offset,
            "timeout": timeout,
            "allowed_updates": ["message"],
        });

        self.call("getUpdates", Body::Json(body)).await
    }

    async fn say(&self, text: &str, reply: Reply) -> Result<i64, OperatorError> {
        let message = MessageOut::new(self.config.chat, text, reply);

        let sent: MessageIn = self.call("sendMessage", Body::Json(json!(message))).await?;

        Ok(sent.message_id)
    }

    async fn call<T: DeserializeOwned + Send + 'static>(
        &self,
        method: &str,
        body: Body,
    ) -> Result<T, OperatorError> {
        let agent = self.agent.clone();
        let token = self.config.token.clone();
        let chat = self.config.chat.to_string();
        let call = method.to_owned();

        tokio::task::spawn_blocking(move || {
            let url = format!("{API}/bot{token}/{call}");
            // the token is the bot: it never reaches a log
            let unreachable = |error: ureq::Error| OperatorError::Unreachable {
                reason: format!("{call}: {}", error.to_string().replace(&token, "<token>")),
            };

            let sent = match body {
                Body::Json(value) => agent.post(&url).send_json(value),
                Body::Photo { png, caption } => {
                    let photo = Part::bytes(&png).file_name("code.png").mime_str("image/png");
                    let photo = photo.map_err(unreachable)?;
                    let form = Form::new()
                        .text("chat_id", &chat)
                        .text("caption", &caption)
                        .part("photo", photo);

                    agent.post(&url).send(form)
                }
            };

            let mut response = sent.map_err(unreachable)?;
            let answer: AnswerIn<T> = response.body_mut().read_json().map_err(unreachable)?;

            if !answer.ok {
                return Err(OperatorError::Refused {
                    call,
                    description: answer.description.unwrap_or_else(|| "no reason given".to_owned()),
                });
            }

            answer.result.ok_or_else(|| OperatorError::Refused {
                call,
                description: "an answer without a result".to_owned(),
            })
        })
        .await
        .map_err(|error| OperatorError::Unreachable {
            reason: error.to_string(),
        })?
    }
}

#[async_trait]
impl Operator for TelegramBot {
    async fn tell(&self, text: &str) -> Result<(), OperatorError> {
        self.say(text, Reply::Free).await?;

        Ok(())
    }

    async fn show_code(&self, link: &str, caption: &str) -> Result<(), OperatorError> {
        let code =
            qrcode::QrCode::new(link.as_bytes()).map_err(|error| OperatorError::Undrawable {
                reason: error.to_string(),
            })?;
        let image = code.render::<image::Luma<u8>>().min_dimensions(512, 512).build();

        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(image)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|error| OperatorError::Undrawable {
                reason: error.to_string(),
            })?;

        let photo = Body::Photo {
            png,
            caption: caption.to_owned(),
        };

        self.call::<Value>("sendPhoto", photo).await?;

        Ok(())
    }

    async fn ask(&self, question: &Question) -> Result<String, OperatorError> {
        let _turn = self.asking.lock().await;
        let (answer, answered) = oneshot::channel();

        *self.waiting.lock().await = Some(answer);

        if let Err(error) = self.say(question.text(), Reply::Forced).await {
            self.waiting.lock().await.take();

            return Err(error);
        }

        let said = answered.await.map_err(|_| OperatorError::Gone)?;

        if question.is_secret() {
            let wiped = json!({ "chat_id": self.config.chat, "message_id": said.message });

            if let Err(error) = self.call::<Value>("deleteMessage", Body::Json(wiped)).await {
                warn!(%error, "the bot can't wipe a secret answer");
                self.tell(
                    "I couldn't delete your answer: please delete it from this chat yourself.",
                )
                .await?;
            }
        }

        Ok(said.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_question_carries_a_reply_markup() {
        let told = json!(MessageOut::new(100, "The finder started.", Reply::Free));
        let asked = json!(MessageOut::new(100, "qr or phone?", Reply::Forced));

        assert_eq!(
            told,
            json!({
                "chat_id": 100,
                "text": "The finder started.",
                "link_preview_options": { "is_disabled": true },
            })
        );
        assert_eq!(
            asked,
            json!({
                "chat_id": 100,
                "text": "qr or phone?",
                "link_preview_options": { "is_disabled": true },
                "reply_markup": { "force_reply": true },
            })
        );
    }
}
