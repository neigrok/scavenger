use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use async_trait::async_trait;
use shopper_actions::chat::{Chat, ChatError, GroupId, Heard, Photo, PressId, TaskLive};
use shopper_domain::answer::Reaction;
use shopper_domain::candidate::{Candidate, CandidateNumber};
use shopper_domain::errand::Errand;
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::picks::{Ending, Pick, Picks};
use shopper_domain::progress::Progress;
use shopper_domain::showing::{LiveMessage, Showing};
use shopper_domain::task::TaskLiveMessage;
use shopper_domain::watch::Round;
use telegram_bot::bot::{Bot, BotError};
use telegram_bot::ids::{ChatId, MessageId as BotMessageId, PressId as BotPressId, UpdateId};
use telegram_bot::messages::Text;
use telegram_bot::pages::Page;
use telegram_bot::updates::{ChatKind, Event};
use time::OffsetDateTime;
use tracing::warn;

use crate::pages::{
    LOCAL_TIME, candidates_page, ending_page, news_page, pick_page, pressed_button, progress_page,
    task_page,
};

// what people write to the shopper's bot, as `Heard`, a batch at a time
pub struct TelegramInbox {
    bot: Bot,
    // the bot's own account, whose chats the messages are in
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

    // waits up to `wait` for something to come; listening again confirms the batch before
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
                        // a private chat is named after its person, who is its sender
                        ChatKind::Private => heard.push(Heard::Message {
                            message: in_chat(message.id()),
                            name: message
                                .sender()
                                .map_or(chat.name(), |sender| sender.name())
                                .to_owned(),
                            username: message
                                .sender()
                                .and_then(|sender| sender.username())
                                .map(str::to_owned),
                            words: message.text().map(str::to_owned),
                            replying_to: message.replying_to().map(in_chat),
                        }),
                        ChatKind::Group | ChatKind::Channel => {
                            heard.push(Heard::Group(GroupId::new(chat.id().value())));
                        }
                    }
                }
                Event::Added(chat) => heard.push(Heard::Group(GroupId::new(chat.id().value()))),
                // a person's chat with the bot has their own id, and a message is found by its chat
                Event::Press(press) => {
                    let Some(button) = pressed_button(press.data()) else {
                        let data = press.data();
                        warn!(data, "the bot passed over a button it doesn't know");
                        continue;
                    };

                    let person = TelegramId::new(press.chat().value());
                    let number = MessageNumber::new(press.message().value());

                    heard.push(Heard::Press {
                        id: PressId::new(press.id().as_str()),
                        message: MessageId::new(self.account, person, number),
                        button,
                    });
                }
                // what the bot doesn't read is nothing to the shopper
                Event::Other => {}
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

// what an errand came to, as it is sent: its header, then each pick with its place among them
struct Answer<'a> {
    doing: &'a str,
    errand: &'a Errand,
    // what it says of all of them, which shows every pick that follows
    header: Page,
    picks: Vec<(usize, &'a Pick)>,
    photos: &'a HashMap<CandidateNumber, Photo>,
    is_silent: bool,
}

// a message of an answer, and the same without its photo, if it has one, for when Telegram won't take it
struct AnswerPage {
    sending: Page,
    without_photo: Option<Page>,
}

impl Answer<'_> {
    // each message with the candidates it shows, in the order sent
    fn messages(&self) -> Vec<(AnswerPage, Vec<CandidateNumber>)> {
        let shown = self.picks.iter().map(|(_, pick)| pick.candidate()).collect();
        let header = AnswerPage {
            sending: self.header.clone(),
            without_photo: None,
        };

        let picks = self.picks.iter().map(|&(place, pick)| {
            let photo = self.photos.get(&pick.candidate());
            let page = AnswerPage {
                sending: pick_page(self.errand, place, pick, photo),
                without_photo: photo.map(|_| pick_page(self.errand, place, pick, None)),
            };

            (page, vec![pick.candidate()])
        });

        [(header, shown)].into_iter().chain(picks).collect()
    }
}

// what the shopper says and shows through its bot
pub struct TelegramChat {
    bot: Bot,
    // the bot's own account, whose chats hold what it sends
    account: TelegramId,
}

impl TelegramChat {
    // the hours its people are awake, by their time
    const DAYTIME: Range<u8> = 8..23;

    // the longest Telegram may ask to wait between an answer's messages before the answer is given up for now
    const LONGEST_WAIT: Duration = Duration::from_secs(60);

    pub fn new(bot: Bot, account: TelegramId) -> Self {
        Self { bot, account }
    }

    async fn send(&self, doing: &str, to: TelegramId, page: &Page) -> Result<MessageId, ChatError> {
        let sent = self.bot.send_page(ChatId::new(to.value()), page).await;
        let number = sent.map_err(|error| Self::trouble(doing, error))?;

        Ok(self.sent_as(to, number))
    }

    // what an errand came to, a message after another: a wait Telegram asks for between them is waited out here, since
    // the answer is sent again whole when it fails, and its reader would see again what went before. One that fails
    // for another reason halfway is sent again whole all the same
    async fn send_answer(&self, answer: Answer<'_>) -> Result<Vec<Showing>, ChatError> {
        let errand = answer.errand;
        let chat = ChatId::new(errand.person().value());

        let mut showings = Vec::new();
        for (page, candidates) in answer.messages() {
            let AnswerPage {
                mut sending,
                mut without_photo,
            } = page;

            let number = loop {
                let sent = match answer.is_silent {
                    true => self.bot.send_silent_page(chat, &sending).await,
                    false => self.bot.send_page(chat, &sending).await,
                };

                match sent {
                    Ok(number) => break number,
                    Err(BotError::Flooded { retry_after, .. })
                        if retry_after <= Self::LONGEST_WAIT =>
                    {
                        tokio::time::sleep(retry_after).await;
                    }
                    // a photo Telegram won't take would keep the pick back, so it goes without
                    Err(error @ BotError::Refused { .. }) => {
                        let Some(without) = without_photo.take() else {
                            return Err(Self::trouble(answer.doing, error));
                        };
                        warn!(errand = %errand.id(), %error, "a pick goes out without its photo");
                        sending = without;
                    }
                    Err(error) => return Err(Self::trouble(answer.doing, error)),
                }
            };

            let message = self.sent_as(errand.person(), number);
            showings.push(Showing::new(message, errand.id(), candidates));
        }

        Ok(showings)
    }

    // what the bot sent, as the shopper knows it
    fn sent_as(&self, to: TelegramId, number: BotMessageId) -> MessageId {
        MessageId::new(self.account, to, MessageNumber::new(number.value()))
    }

    // a message as the Bot API finds it: in a chat of this bot alone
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

        let chat = ChatId::new(message.person().value());

        Ok((chat, BotMessageId::new(message.number().value())))
    }

    // the Bot API's troubles by what can be done about them; an answer that no longer reads came after the bot did
    // what it was told, so it isn't tried again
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

    // as a person writes in a chat: plain words, with nothing in them read as markup
    async fn say(&self, to: TelegramId, text: &str) -> Result<MessageId, ChatError> {
        let chat = ChatId::new(to.value());

        let sent = self.bot.send_text(chat, &Text::new(text)).await;
        let number = sent.map_err(|error| Self::trouble("say a line", error))?;

        Ok(self.sent_as(to, number))
    }

    async fn react(&self, message: MessageId, reaction: Reaction) -> Result<(), ChatError> {
        let doing = "react to a message";
        let (chat, message) = self.found(doing, message)?;

        let reacted = self.bot.react(chat, message, reaction.emoji()).await;

        reacted.map_err(|error| Self::trouble(doing, error))
    }

    async fn show_progress(
        &self,
        to: TelegramId,
        progress: &Progress,
    ) -> Result<MessageId, ChatError> {
        self.send("show how an errand is going", to, &progress_page(progress)).await
    }

    async fn redraw_progress(
        &self,
        live: &LiveMessage,
        progress: &Progress,
    ) -> Result<(), ChatError> {
        let doing = "redraw how an errand is going";
        let (chat, message) = self.found(doing, live.message())?;

        self.bot
            .edit_page(chat, message, &progress_page(progress))
            .await
            .map_err(|error| Self::trouble(doing, error))
    }

    async fn show_ending(
        &self,
        errand: &Errand,
        ending: &Ending,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<Vec<Showing>, ChatError> {
        let picks = ending.picks().map(Picks::picks).unwrap_or_default();
        let picks = (1..).zip(picks).collect();

        self.send_answer(Answer {
            doing: "show what an errand came to",
            errand,
            header: ending_page(errand, ending),
            picks,
            photos,
            is_silent: false,
        })
        .await
    }

    // news that comes at night can wait for the morning to be heard
    async fn show_news(
        &self,
        errand: &Errand,
        round: &Round,
        picks: &Picks,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<Vec<Showing>, ChatError> {
        let news = (1..).zip(picks.picks());
        let news = news.filter(|(_, pick)| round.news().contains(&pick.candidate())).collect();
        let hour = OffsetDateTime::now_utc().to_offset(LOCAL_TIME).hour();

        self.send_answer(Answer {
            doing: "show what a watch found",
            errand,
            header: news_page(errand, round, picks),
            picks: news,
            photos,
            is_silent: !Self::DAYTIME.contains(&hour),
        })
        .await
    }

    async fn show_candidates(
        &self,
        to: TelegramId,
        candidates: &[&Candidate],
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<MessageId, ChatError> {
        self.send(
            "show what was found",
            to,
            &candidates_page(candidates, photos),
        )
        .await
    }

    async fn show_task_live(
        &self,
        to: TelegramId,
        reply_to: MessageId,
        live: &TaskLive,
    ) -> Result<MessageId, ChatError> {
        let chat = ChatId::new(to.value());
        let reply = BotMessageId::new(reply_to.number().value());
        let sent = self
            .bot
            .send_page_reply(chat, &task_page(live), reply)
            .await
            .map_err(|error| Self::trouble("show how a task goes", error))?;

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
            .map_err(|error| Self::trouble(doing, error))
    }

    async fn answer_press(&self, press: &PressId, notice: &str) -> Result<(), ChatError> {
        self.bot
            .answer_press(&BotPressId::new(press.as_str()), Some(notice))
            .await
            .map_err(|error| Self::trouble("answer a press", error))
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.bot
            .leave(ChatId::new(group.value()))
            .await
            .map_err(|error| Self::trouble("leave a group", error))
    }
}
