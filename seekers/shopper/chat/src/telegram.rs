use std::time::Duration;

use async_trait::async_trait;
use shopper_actions::chat::{Chat, ChatError, GroupId, Heard};
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;
use telegram_bot::bot::{Bot, BotError};
use telegram_bot::ids::{ChatId, UpdateId};
use telegram_bot::messages::Text;
use telegram_bot::updates::{ChatKind, Event};
use tracing::warn;

// what people write to the shopper's bot, as `Heard`, a batch at a time
pub struct TelegramInbox {
    bot: Bot,
    last: Option<UpdateId>,
}

impl TelegramInbox {
    pub fn new(bot: Bot) -> Self {
        Self { bot, last: None }
    }

    // waits up to `wait` for something to come; listening again confirms the batch before
    pub async fn listen(&mut self, wait: Duration) -> Result<Vec<Heard>, BotError> {
        let updates = self.bot.updates_after(self.last, wait).await?;
        let mut heard = Vec::new();

        for update in updates {
            self.last = Some(update.id());

            match update.event() {
                Event::Message(message) => {
                    let chat = message.chat();

                    match chat.kind() {
                        ChatKind::Private => heard.push(Heard::Message {
                            from: TelegramId::new(chat.id().value()),
                            number: MessageNumber::new(message.id().value()),
                            words: message.text().map(str::to_owned),
                        }),
                        ChatKind::Group | ChatKind::Channel => {
                            heard.push(Heard::Group(GroupId::new(chat.id().value())));
                        }
                    }
                }
                Event::Added(chat) => heard.push(Heard::Group(GroupId::new(chat.id().value()))),
                // no button is shown yet, and what the bot doesn't read is nothing to the shopper
                Event::Press(_) | Event::Other => {}
                Event::Unreadable { reason } => {
                    warn!(reason, "the bot passed over an update it can't read");
                }
            }
        }

        Ok(heard)
    }

    // confirms the last batch, so the next start hears none of it again
    pub async fn confirm(&self) -> Result<(), BotError> {
        self.bot.updates_after(self.last, Duration::ZERO).await?;

        Ok(())
    }
}

// what the shopper says through its bot, as plain text
pub struct TelegramChat {
    bot: Bot,
}

impl TelegramChat {
    pub fn new(bot: Bot) -> Self {
        Self { bot }
    }
}

#[async_trait]
impl Chat for TelegramChat {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError> {
        self.bot
            .send_text(ChatId::new(to.value()), &Text::new(text))
            .await
            .map_err(|error| ChatError::new("say a line", &error.to_string()))?;

        Ok(())
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.bot
            .leave(ChatId::new(group.value()))
            .await
            .map_err(|error| ChatError::new("leave a group", &error.to_string()))
    }
}
