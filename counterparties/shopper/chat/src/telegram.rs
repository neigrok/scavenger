use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use shopper_actions::chat::{Chat, ChatError, GroupId, Heard, Photo, PressId, TaskLive};
use shopper_domain::answer::Reaction;
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Task, TaskLiveMessage, TaskShowing};
use shopper_domain::task_picks::ListingPicks;
use telegram_bot::bot::{Bot, BotError};
use telegram_bot::ids::{ChatId, MessageId as BotMessageId, PressId as BotPressId, UpdateId};
use telegram_bot::messages::Text;
use telegram_bot::updates::{ChatKind, Event};
use tracing::warn;

use crate::pages::{pressed_button, task_listing_page, task_page, task_pick_page};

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
                Event::Press(press) => {
                    let Some(button) = pressed_button(press.data()) else {
                        warn!(
                            data = press.data(),
                            "the bot passed over a button it doesn't know"
                        );
                        continue;
                    };
                    let person = TelegramId::new(press.chat().value());
                    heard.push(Heard::Press {
                        id: PressId::new(press.id().as_str()),
                        message: MessageId::new(
                            self.account,
                            person,
                            MessageNumber::new(press.message().value()),
                        ),
                        button,
                    });
                }
                Event::Other => {}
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
        let sent = self
            .bot
            .send_text(ChatId::new(to.value()), &Text::new(text))
            .await
            .map_err(|e| Self::trouble("say a line", e))?;
        Ok(self.sent_as(to, sent))
    }

    async fn reply(
        &self,
        to: TelegramId,
        text: &str,
        reply_to: MessageId,
    ) -> Result<MessageId, ChatError> {
        let sent = self
            .bot
            .send_text_reply(
                ChatId::new(to.value()),
                &Text::new(text),
                BotMessageId::new(reply_to.number().value()),
            )
            .await
            .map_err(|e| Self::trouble("reply", e))?;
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
                &task_page(live),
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
            .edit_page(chat, message, &task_page(view))
            .await
            .map_err(|e| Self::trouble(doing, e))
    }

    async fn show_task_picks(
        &self,
        task: &Task,
        picks: &ListingPicks,
        listings: &[Listing],
        photos: &HashMap<ListingNumber, Photo>,
    ) -> Result<Vec<TaskShowing>, ChatError> {
        let chat = ChatId::new(task.person().value());
        let mut shown = Vec::new();
        let count = picks.picks().len();
        for (index, pick) in picks.picks().iter().enumerate() {
            let listing = listings.iter().find(|l| l.number() == pick.listing());
            let page = task_pick_page(
                index + 1,
                pick,
                listing,
                photos.get(&pick.listing()),
                index + 1 == count,
            );
            let sent = self
                .bot
                .send_page(chat, &page)
                .await
                .map_err(|e| Self::trouble("show a pick", e))?;
            shown.push(TaskShowing::new(
                task.id(),
                self.sent_as(task.person(), sent),
                vec![pick.listing()],
            ));
        }
        Ok(shown)
    }

    async fn show_task_listings(
        &self,
        task: &Task,
        listings: &[&Listing],
        photos: &HashMap<ListingNumber, Photo>,
    ) -> Result<Vec<TaskShowing>, ChatError> {
        let chat = ChatId::new(task.person().value());
        let mut shown = Vec::new();
        for listing in listings {
            let sent = self
                .bot
                .send_page(
                    chat,
                    &task_listing_page(listing, photos.get(&listing.number())),
                )
                .await
                .map_err(|e| Self::trouble("show a listing", e))?;
            shown.push(TaskShowing::new(
                task.id(),
                self.sent_as(task.person(), sent),
                vec![listing.number()],
            ));
        }
        Ok(shown)
    }

    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError> {
        self.bot
            .answer_press(&BotPressId::new(press.as_str()), Some(notice))
            .await
            .map_err(|e| Self::trouble("answer a press", e))
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.bot
            .leave(ChatId::new(group.value()))
            .await
            .map_err(|e| Self::trouble("leave a group", e))
    }
}
