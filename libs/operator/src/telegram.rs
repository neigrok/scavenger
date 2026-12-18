use std::io::Cursor;
use std::time::Duration;

use async_trait::async_trait;
use telegram_bot::bot::Bot;
use telegram_bot::ids::{ChatId, MessageId};
use telegram_bot::messages::{Photo, Text, Upload};
use telegram_bot::updates::Event;
use tokio::sync::{Mutex, mpsc, oneshot};
use tracing::warn;

use crate::{Operator, OperatorError, Question};

// the operator's private chat with a bot of their own
pub struct TelegramOperator {
    bot: Bot,
    chat: ChatId,
    asking: Mutex<()>,
    waiting: Mutex<Option<oneshot::Sender<Said>>>,
}

struct Said {
    message: MessageId,
    text: String,
}

impl TelegramOperator {
    pub fn new(bot: Bot, chat: ChatId) -> Self {
        Self {
            bot,
            chat,
            asking: Mutex::new(()),
            waiting: Mutex::new(None),
        }
    }

    // reads the operator's chat for good: a reply goes to the question waiting for it, anything else to `said`
    pub async fn listen(&self, said: mpsc::Sender<String>) {
        // what was written while nobody listened is passed over: a question still open is asked again
        let newest = self.bot.newest_update().await.ok().flatten();
        let mut last = newest.map(|update| update.id());

        loop {
            let updates = match self.bot.updates_after(last, Duration::from_secs(30)).await {
                Ok(updates) => updates,
                Err(error) => {
                    warn!(%error, "the bot can't read its chat yet");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };

            for update in updates {
                last = Some(update.id());

                let message = match update.event() {
                    Event::Message(message) => message,
                    Event::Unreadable { reason } => {
                        warn!(reason, "the bot passed over an update it can't read");
                        continue;
                    }
                    Event::Press(_) | Event::Added(_) | Event::Other => continue,
                };

                if message.chat().id() != self.chat {
                    warn!(
                        chat = message.chat().id().value(),
                        "a chat other than the operator's wrote to the bot"
                    );
                    continue;
                }

                let Some(text) = message.text() else {
                    continue;
                };

                let waiting = self.waiting.lock().await.take();

                match waiting {
                    Some(question) => {
                        let answer = Said {
                            message: message.id(),
                            text: text.to_owned(),
                        };

                        if question.send(answer).is_err() {
                            warn!("an answer came for a question nobody waits on anymore");
                        }
                    }
                    // the bot never waits on its listener: a question's answer must get through meanwhile
                    None => match said.try_send(text.to_owned()) {
                        Ok(()) => {}
                        Err(mpsc::error::TrySendError::Full(text)) => {
                            warn!(
                                text,
                                "the counterparty is busy, so a message to it is passed over"
                            );
                        }
                        Err(mpsc::error::TrySendError::Closed(_)) => return,
                    },
                }
            }
        }
    }
}

#[async_trait]
impl Operator for TelegramOperator {
    async fn tell(&self, text: &str) -> Result<(), OperatorError> {
        self.bot.send_text(self.chat, &Text::new(text)).await?;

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

        let photo = Photo::new(Upload::new("code.png", "image/png", png), caption);
        self.bot.send_photo(self.chat, &photo).await?;

        Ok(())
    }

    async fn ask(&self, question: &Question) -> Result<String, OperatorError> {
        let _turn = self.asking.lock().await;
        let (answer, answered) = oneshot::channel();

        *self.waiting.lock().await = Some(answer);

        let asked = Text::new(question.text()).forcing_reply();

        if let Err(error) = self.bot.send_text(self.chat, &asked).await {
            self.waiting.lock().await.take();

            return Err(OperatorError::Bot(error));
        }

        let said = answered.await.map_err(|_| OperatorError::Gone)?;

        if question.is_secret()
            && let Err(error) = self.bot.delete(self.chat, said.message).await
        {
            warn!(%error, "the bot can't wipe a secret answer");
            self.tell("I couldn't delete your answer: please delete it from this chat yourself.")
                .await?;
        }

        Ok(said.text)
    }
}
