use std::io::Cursor;
use std::time::Duration;

use async_trait::async_trait;
use maintenance_actions::chat::{ChatError, Heard, OperatorChat};
use maintenance_domain::conversation::Wrote;
use maintenance_domain::ids::{ChatMessage, PressToken};
use maintenance_domain::question::{Choice, Form, Question};
use telegram_bot::bot::Bot;
use telegram_bot::ids::{ChatId, MessageId, PressId, UpdateId};
use telegram_bot::messages::{Button, Buttons, Photo, Text, Upload};
use telegram_bot::pages::{Block, Page};
use telegram_bot::updates::Event;
use tracing::warn;

// the operator's private chat with the maintenance bot
pub struct TelegramChat {
    bot: Bot,
    chat: ChatId,
}

impl TelegramChat {
    pub fn new(bot: Bot, chat: ChatId) -> Self {
        Self { bot, chat }
    }
}

#[async_trait]
impl OperatorChat for TelegramChat {
    async fn tell(&self, text: &str) -> Result<(), ChatError> {
        let sent = self.bot.send_text(self.chat, &Text::new(text)).await;
        sent.map_err(|error| ChatError::new("tell the operator", &error.to_string()))?;

        Ok(())
    }

    async fn show_code(&self, link: &str, caption: &str) -> Result<(), ChatError> {
        let undrawable = |reason: String| ChatError::new("draw a code", &reason);

        let code =
            qrcode::QrCode::new(link.as_bytes()).map_err(|error| undrawable(error.to_string()))?;
        let image = code.render::<image::Luma<u8>>().min_dimensions(512, 512).build();
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(image)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|error| undrawable(error.to_string()))?;

        let photo = Photo::new(Upload::new("code.png", "image/png", png), caption);
        let sent = self.bot.send_photo(self.chat, &photo).await;
        sent.map_err(|error| ChatError::new("show the operator a code", &error.to_string()))?;

        Ok(())
    }

    // a question answered in words waits for a reply; one answered by a choice is a page with a button for each
    async fn show(&self, question: &Question) -> Result<ChatMessage, ChatError> {
        let asked = format!("{}: {}", question.asker(), question.text());

        let sent = match question.form() {
            Form::Written { .. } => {
                self.bot.send_text(self.chat, &Text::new(&asked).forcing_reply()).await
            }
            Form::Chosen { .. } => {
                let buttons = question.buttons();
                let buttons =
                    buttons.iter().map(|(words, choice)| Button::press(words, &choice.data()));
                let page = Page::new()
                    .with_block(Block::plain(&asked))
                    .with_block(Block::Buttons(buttons.collect()));

                self.bot.send_page(self.chat, &page).await
            }
        };
        let message = sent
            .map_err(|error| ChatError::new("show the operator a question", &error.to_string()))?;

        Ok(ChatMessage::new(message.value()))
    }

    async fn settle(&self, question: &Question, answer: Option<&str>) -> Result<(), ChatError> {
        let Some(shown) = question.shown() else {
            return Ok(());
        };
        let message = MessageId::new(shown.value());

        let asked = format!("{}: {}", question.asker(), question.text());
        let answered = format!("→ {}", answer.unwrap_or("answered"));
        let page = Page::new().with_block(Block::plain(&asked)).with_block(Block::plain(&answered));
        let settled = self.bot.edit_page(self.chat, message, &page).await;
        settled.map_err(|error| ChatError::new("settle a question", &error.to_string()))?;

        // a page drawn without its buttons has none, but a message may keep them through an edit
        let cleared = self.bot.set_buttons(self.chat, message, &Buttons::new()).await;
        cleared.map_err(|error| {
            ChatError::new("take a question's buttons away", &error.to_string())
        })?;

        Ok(())
    }

    async fn wipe(&self, message: ChatMessage) -> Result<(), ChatError> {
        let wiped = self.bot.delete(self.chat, MessageId::new(message.value())).await;
        wiped.map_err(|error| ChatError::new("wipe a message", &error.to_string()))?;

        Ok(())
    }

    async fn acknowledge(&self, press: &PressToken, notice: Option<&str>) -> Result<(), ChatError> {
        let answered = self.bot.answer_press(&PressId::new(press.as_str()), notice).await;
        answered.map_err(|error| ChatError::new("answer a press", &error.to_string()))?;

        Ok(())
    }
}

// what the operator does in their chat with the bot, as it comes; anyone else's doings are passed over
pub struct TelegramInbox {
    bot: Bot,
    chat: ChatId,
    last: Option<UpdateId>,
}

impl TelegramInbox {
    pub fn new(bot: Bot, chat: ChatId) -> Self {
        Self {
            bot,
            chat,
            last: None,
        }
    }

    // waits up to `wait` for something to come; what came before is confirmed by asking after it
    pub async fn heard(&mut self, wait: Duration) -> Result<Vec<Heard>, ChatError> {
        let updates = self.bot.updates_after(self.last, wait).await;
        let updates =
            updates.map_err(|error| ChatError::new("hear the operator", &error.to_string()))?;

        let mut heard = Vec::new();
        for update in updates {
            self.last = Some(update.id());

            match update.event() {
                Event::Message(message) if message.chat().id() != self.chat => {
                    warn!("a chat other than the operator's wrote to the maintenance bot");
                }
                Event::Message(message) => {
                    let Some(text) = message.text() else {
                        continue;
                    };
                    let replying_to =
                        message.replying_to().map(|replied| ChatMessage::new(replied.value()));

                    heard.push(Heard::Wrote(Wrote::new(
                        ChatMessage::new(message.id().value()),
                        text,
                        replying_to,
                    )));
                }
                Event::Press(press) if press.chat() != self.chat => {
                    warn!(
                        "a chat other than the operator's pressed a button of the maintenance bot"
                    );
                }
                Event::Press(press) => heard.push(Heard::Pressed {
                    press: PressToken::new(press.id().as_str()),
                    choice: Choice::parsed(press.data()),
                }),
                Event::Unreadable { reason } => {
                    warn!(
                        reason,
                        "the maintenance bot passed over an update it can't read"
                    );
                }
                Event::Added(_) | Event::Other => {}
            }
        }

        Ok(heard)
    }

    // what was heard last is confirmed, so Telegram doesn't send it again
    pub async fn confirm(&self) -> Result<(), ChatError> {
        let confirmed = self.bot.updates_after(self.last, Duration::ZERO).await;
        confirmed.map_err(|error| ChatError::new("confirm what was heard", &error.to_string()))?;

        Ok(())
    }
}
