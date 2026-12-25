use std::time::Duration;

use async_trait::async_trait;
use shopper_actions::chat::{Chat, ChatError, GroupId, Heard, Photo, TaskLive};
use shopper_domain::answer::Reaction;
use shopper_domain::listing::Listing;
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Task, TaskLiveMessage};
use telegram_bot::bot::{Bot, BotError};
use telegram_bot::ids::{ChatId, MessageId as BotMessageId, UpdateId};
use telegram_bot::messages::{Photo as BotPhoto, Text, Upload};
use telegram_bot::pages::{Block, Page};
use telegram_bot::updates::{ChatKind, Event};
use tracing::warn;

use crate::words::{listing_words, progress_words};

pub struct TelegramInbox {
    bot: Bot,
    account: TelegramId,
    last: Option<UpdateId>,
}

impl TelegramInbox {
    pub fn new(bot: Bot, account: TelegramId) -> Self {
        Self {
            bot,
            account,
            last: None,
        }
    }

    pub async fn listen(&mut self, wait: Duration) -> Result<Vec<Heard>, BotError> {
        let updates = self.bot.updates_after(self.last, wait).await?;
        let mut heard = Vec::new();
        for update in updates {
            self.last = Some(update.id());
            match update.event() {
                Event::Message(message) => {
                    let chat = message.chat();
                    let person = TelegramId::new(chat.id().value());
                    let in_chat = |number: BotMessageId| {
                        MessageId::new(self.account, person, MessageNumber::new(number.value()))
                    };
                    match chat.kind() {
                        ChatKind::Private => heard.push(Heard::Message {
                            message: in_chat(message.id()),
                            name: message.sender().map_or(chat.name(), |s| s.name()).to_owned(),
                            username: message
                                .sender()
                                .and_then(|s| s.username())
                                .map(str::to_owned),
                            words: message.text().map(str::to_owned),
                            replying_to: message.replying_to().map(in_chat),
                        }),
                        ChatKind::Group | ChatKind::Channel => {
                            heard.push(Heard::Group(GroupId::new(chat.id().value())))
                        }
                    }
                }
                Event::Added(chat) => heard.push(Heard::Group(GroupId::new(chat.id().value()))),
                // no message of its carries a button any more, though old ones in a chat may
                Event::Press(_) | Event::Other => {}
                Event::Unreadable { reason } => {
                    warn!(reason, "the bot passed over an update it can't read")
                }
            }
        }
        Ok(heard)
    }

    pub async fn confirm(&self) -> Result<(), BotError> {
        self.bot.updates_after(self.last, Duration::ZERO).await?;
        Ok(())
    }
}

pub struct TelegramChat {
    bot: Bot,
    account: TelegramId,
}

impl TelegramChat {
    pub fn new(bot: Bot, account: TelegramId) -> Self {
        Self { bot, account }
    }

    fn sent_as(&self, to: TelegramId, number: BotMessageId) -> MessageId {
        MessageId::new(self.account, to, MessageNumber::new(number.value()))
    }

    fn found(&self, doing: &str, message: MessageId) -> Result<(ChatId, BotMessageId), ChatError> {
        if message.bot() != self.account {
            return Err(ChatError::Refused {
                doing: doing.to_owned(),
                reason: format!(
                    "the message is in a chat of bot {}, not of this one",
                    message.bot()
                ),
            });
        }
        Ok((
            ChatId::new(message.person().value()),
            BotMessageId::new(message.number().value()),
        ))
    }

    pub fn trouble(doing: &str, error: BotError) -> ChatError {
        let doing = doing.to_owned();
        let reason = error.to_string();
        match error {
            BotError::Unreachable { .. } | BotError::Unserved { .. } => {
                ChatError::Unavailable { doing, reason }
            }
            BotError::Flooded { retry_after, .. } => ChatError::Flooded {
                doing,
                wait: retry_after,
            },
            BotError::Refused { .. }
            | BotError::Unsendable { .. }
            | BotError::Unreadable { .. } => ChatError::Refused { doing, reason },
        }
    }
}

#[async_trait]
impl Chat for TelegramChat {
    fn bot(&self) -> TelegramId {
        self.account
    }

    async fn say(&self, to: TelegramId, text: &str) -> Result<MessageId, ChatError> {
        let chat = ChatId::new(to.value());
        let sent = self.bot.send_text(chat, &Text::new(text)).await;
        let sent = sent.map_err(|error| Self::trouble("say a line", error))?;
        Ok(self.sent_as(to, sent))
    }

    async fn reply(
        &self,
        to: TelegramId,
        text: &str,
        reply_to: MessageId,
    ) -> Result<MessageId, ChatError> {
        let chat = ChatId::new(to.value());
        let reply_to = BotMessageId::new(reply_to.number().value());
        let sent = self.bot.send_text_reply(chat, &Text::new(text), reply_to).await;
        let sent = sent.map_err(|error| Self::trouble("reply", error))?;
        Ok(self.sent_as(to, sent))
    }

    async fn react(&self, message: MessageId, reaction: Reaction) -> Result<(), ChatError> {
        let doing = "react to a message";
        let (chat, message) = self.found(doing, message)?;
        self.bot.react(chat, message, reaction.emoji()).await.map_err(|e| Self::trouble(doing, e))
    }

    async fn show_task_live(
        &self,
        to: TelegramId,
        reply_to: MessageId,
        live: &TaskLive,
    ) -> Result<MessageId, ChatError> {
        let sent = self
            .bot
            .send_page_reply(
                ChatId::new(to.value()),
                &Page::new().with_block(Block::plain(&progress_words(live))),
                BotMessageId::new(reply_to.number().value()),
            )
            .await
            .map_err(|e| Self::trouble("show how a task goes", e))?;
        Ok(self.sent_as(to, sent))
    }

    async fn redraw_task_live(
        &self,
        live: &TaskLiveMessage,
        view: &TaskLive,
    ) -> Result<(), ChatError> {
        let doing = "redraw how a task goes";
        let (chat, message) = self.found(doing, live.message())?;
        self.bot
            .edit_page(
                chat,
                message,
                &Page::new().with_block(Block::plain(&progress_words(view))),
            )
            .await
            .map_err(|e| Self::trouble(doing, e))
    }

    async fn show_task_listing(
        &self,
        task: &Task,
        listing: &Listing,
        photo: Option<&Photo>,
    ) -> Result<(), ChatError> {
        let chat = ChatId::new(task.person().value());
        let words = listing_words(task, listing);

        let sent = match photo {
            Some(photo) => {
                let file = Upload::new(photo.name(), photo.media_type(), photo.bytes().to_vec());
                self.bot.send_photo(chat, &BotPhoto::new(file, &words)).await
            }
            None => self.bot.send_text(chat, &Text::new(&words)).await,
        };

        sent.map(|_| ()).map_err(|error| Self::trouble("show a listing", error))
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.bot
            .leave(ChatId::new(group.value()))
            .await
            .map_err(|e| Self::trouble("leave a group", e))
    }
}
