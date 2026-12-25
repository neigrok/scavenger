use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::Agent;
use ureq::unversioned::multipart::{Form, Part};

use crate::calls::Call;
use crate::ids::{ChatId, MessageId, PressId, UpdateId, UserId};
use crate::messages::{Buttons, Photo, Text, Upload};
use crate::pages::Page;
use crate::updates::{Chat, Event, Update};

// Telegram is given this long to answer, past what a call asks it to wait
const ANSWER: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BotError {
    #[error("the bot can't reach Telegram for its {call}: {reason}")]
    Unreachable { call: String, reason: String },
    #[error("the bot's {call} can't be sent: {reason}")]
    Unsendable { call: String, reason: String },
    #[error("Telegram's answer to the bot's {call} no longer reads: {reason}")]
    Unreadable { call: String, reason: String },
    // asked again, it would be refused again: a chat that blocked the bot, a photo that isn't one
    #[error("Telegram refused the bot's {call}: {description}")]
    Refused { call: String, description: String },
    // not the call's fault: Telegram is in trouble, or no longer knows the bot's token
    #[error("Telegram can't take the bot's {call} now: {description}")]
    Unserved { call: String, description: String },
    #[error("Telegram asks the bot to wait {} s before its next {call}", retry_after.as_secs())]
    Flooded { call: String, retry_after: Duration },
}

// a bot of one's own, over Telegram's Bot API: Telegram's words stay in here
pub struct Bot {
    agent: Agent,
    api: String,
    token: String,
}

impl Bot {
    pub const API: &str = "https://api.telegram.org";

    pub fn new(token: &str) -> Self {
        let agent = Agent::config_builder().http_status_as_error(false).build().new_agent();

        Self {
            agent,
            api: Self::API.to_owned(),
            token: token.to_owned(),
        }
    }

    // another server that speaks the Bot API, in place of Telegram's own
    pub fn with_api(self, api: &str) -> Self {
        Self {
            api: api.trim_end_matches('/').to_owned(),
            ..self
        }
    }

    // the bot's own account, named by its token before the colon; none for a token that isn't one
    pub fn id(&self) -> Option<UserId> {
        let (id, _) = self.token.split_once(':')?;

        id.parse().ok().map(UserId::new)
    }

    // the updates after the last one taken, waiting up to `wait` for one to come; Telegram sends again every
    // update after the last one a bot names, so a bot names only what it has taken
    pub async fn updates_after(
        &self,
        last: Option<UpdateId>,
        wait: Duration,
    ) -> Result<Vec<Update>, BotError> {
        let call = Call::get_updates(last, wait);
        let method = call.method();

        let updates: Vec<Value> = self.call(call).await?;

        updates.into_iter().map(Update::read).collect::<Result<_, _>>().map_err(|error| {
            BotError::Unreadable {
                call: method.to_owned(),
                reason: error.to_string(),
            }
        })
    }

    // the newest update, every one before it confirmed: how a bot passes over what came while it was away
    pub async fn newest_update(&self) -> Result<Option<Update>, BotError> {
        let call = Call::get_newest_update();
        let method = call.method();

        let updates: Vec<Value> = self.call(call).await?;

        let Some(newest) = updates.into_iter().next_back() else {
            return Ok(None);
        };

        let newest = Update::read(newest).map_err(|error| BotError::Unreadable {
            call: method.to_owned(),
            reason: error.to_string(),
        })?;

        Ok(Some(newest))
    }

    // the chats that wrote to the bot lately, their messages left for the bot to take
    pub async fn recent_chats(&self) -> Result<Vec<Chat>, BotError> {
        let mut chats = Vec::<Chat>::new();

        for update in self.updates_after(None, Duration::ZERO).await? {
            let chat = match update.event() {
                Event::Message(message) => message.chat(),
                Event::Added(chat) => chat,
                Event::Press(_) | Event::Other | Event::Unreadable { .. } => continue,
            };

            if !chats.contains(chat) {
                chats.push(chat.clone());
            }
        }

        Ok(chats)
    }

    pub async fn send_text(&self, chat: ChatId, text: &Text) -> Result<MessageId, BotError> {
        let sent: SentIn = self.call(Call::send_message(chat, text)).await?;

        Ok(sent.message_id)
    }

    pub async fn send_text_reply(
        &self,
        chat: ChatId,
        text: &Text,
        reply_to: MessageId,
    ) -> Result<MessageId, BotError> {
        let sent: SentIn = self.call(Call::send_message_reply(chat, text, reply_to)).await?;
        Ok(sent.message_id)
    }

    pub async fn send_photo(&self, chat: ChatId, photo: &Photo) -> Result<MessageId, BotError> {
        let sent: SentIn = self.call(Call::send_photo(chat, photo)).await?;

        Ok(sent.message_id)
    }

    pub async fn send_page(&self, chat: ChatId, page: &Page) -> Result<MessageId, BotError> {
        let sent: SentIn = self.call(Call::send_rich_message(chat, page)).await?;

        Ok(sent.message_id)
    }

    pub async fn send_page_reply(
        &self,
        chat: ChatId,
        page: &Page,
        reply_to: MessageId,
    ) -> Result<MessageId, BotError> {
        let sent: SentIn = self.call(Call::send_rich_message_reply(chat, page, reply_to)).await?;

        Ok(sent.message_id)
    }

    pub async fn send_silent_page(&self, chat: ChatId, page: &Page) -> Result<MessageId, BotError> {
        let sent: SentIn = self.call(Call::send_silent_rich_message(chat, page)).await?;

        Ok(sent.message_id)
    }

    // a page already as asked is left as it is
    pub async fn edit_page(
        &self,
        chat: ChatId,
        message: MessageId,
        page: &Page,
    ) -> Result<(), BotError> {
        let call = Call::edit_message_text(chat, message, page);

        match self.call::<Value>(call).await {
            Ok(_) => Ok(()),
            Err(BotError::Refused { description, .. })
                if description.contains("message is not modified") =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    // one emoji under someone's message, in place of any the bot put there before
    pub async fn react(
        &self,
        chat: ChatId,
        message: MessageId,
        emoji: &str,
    ) -> Result<(), BotError> {
        self.call::<Value>(Call::set_message_reaction(chat, message, emoji)).await?;

        Ok(())
    }

    // every photo, in albums of up to ten as even as they can be; a lone photo as itself
    pub async fn send_album(
        &self,
        chat: ChatId,
        photos: &[Upload],
    ) -> Result<Vec<MessageId>, BotError> {
        let mut sent = Vec::new();

        for call in Call::send_photos(chat, photos) {
            let shown: ShownIn = self.call(call).await?;

            sent.extend(shown.message_ids());
        }

        Ok(sent)
    }

    // no buttons at all take a message's buttons away; buttons already as asked are left as they are
    pub async fn set_buttons(
        &self,
        chat: ChatId,
        message: MessageId,
        buttons: &Buttons,
    ) -> Result<(), BotError> {
        let call = Call::edit_message_reply_markup(chat, message, buttons);

        match self.call::<Value>(call).await {
            Ok(_) => Ok(()),
            Err(BotError::Refused { description, .. })
                if description.contains("message is not modified") =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    // a press waits in the person's app for a few seconds: one answered later has nothing left to answer
    pub async fn answer_press(
        &self,
        press: &PressId,
        notice: Option<&str>,
    ) -> Result<(), BotError> {
        let call = Call::answer_callback_query(press, notice);

        match self.call::<Value>(call).await {
            Ok(_) => Ok(()),
            Err(BotError::Refused { description, .. })
                if description.contains("query is too old") =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    // a message already gone is as good as deleted
    pub async fn delete(&self, chat: ChatId, message: MessageId) -> Result<(), BotError> {
        let call = Call::delete_message(chat, message);

        match self.call::<Value>(call).await {
            Ok(_) => Ok(()),
            Err(BotError::Refused { description, .. })
                if description.contains("message to delete not found") =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    // a chat the bot is no longer in, or never saw, is as good as left
    pub async fn leave(&self, chat: ChatId) -> Result<(), BotError> {
        let call = Call::leave_chat(chat);

        match self.call::<Value>(call).await {
            Ok(_) => Ok(()),
            Err(BotError::Refused { description, .. })
                if description.contains("is not a member")
                    || description.contains("was kicked")
                    || description.contains("chat not found") =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    async fn call<T: DeserializeOwned + Send + 'static>(&self, call: Call) -> Result<T, BotError> {
        let agent = self.agent.clone();
        let api = self.api.clone();
        let token = self.token.clone();
        let method = call.method();

        let answered = tokio::task::spawn_blocking(move || {
            let url = format!("{api}/bot{token}/{method}");
            let posted =
                agent.post(&url).config().timeout_global(Some(call.wait() + ANSWER)).build();
            // the token is the bot: it never reaches a log
            let unreachable = |error: ureq::Error| BotError::Unreachable {
                call: method.to_owned(),
                reason: error.to_string().replace(&token, "<token>"),
            };

            let sent = match call.uploads() {
                [] => posted.send_json(call.parameters()),
                uploads => {
                    let fields = call.form_fields();
                    let mut form = Form::new();

                    for (name, value) in &fields {
                        form = form.text(name, value);
                    }

                    for (name, upload) in uploads {
                        let part = Part::bytes(upload.bytes())
                            .file_name(upload.name())
                            .mime_str(upload.media_type())
                            .map_err(|error| BotError::Unsendable {
                                call: method.to_owned(),
                                reason: format!(
                                    "{} is not a media type: {error}",
                                    upload.media_type()
                                ),
                            })?;

                        form = form.part(name, part);
                    }

                    posted.send(form)
                }
            };

            let mut response = sent.map_err(unreachable)?;
            let body = response.body_mut().read_to_string().map_err(unreachable)?;

            let answer: AnswerIn<T> =
                serde_json::from_str(&body).map_err(|error| BotError::Unreadable {
                    call: method.to_owned(),
                    reason: error.to_string(),
                })?;

            answer.result(method)
        });

        answered.await.map_err(|error| BotError::Unsendable {
            call: method.to_owned(),
            reason: format!("the call stopped before Telegram answered: {error}"),
        })?
    }
}

// how Telegram answers every call: a result, or why there is none
#[derive(Deserialize)]
struct AnswerIn<T> {
    ok: bool,
    result: Option<T>,
    error_code: Option<u16>,
    description: Option<String>,
    parameters: Option<ParametersIn>,
}

#[derive(Deserialize)]
struct ParametersIn {
    retry_after: Option<u64>,
}

// the message a call sent
#[derive(Deserialize)]
struct SentIn {
    message_id: MessageId,
}

// what showing photos sent: one photo, or an album's photos
#[derive(Deserialize)]
#[serde(untagged)]
enum ShownIn {
    Photo(SentIn),
    Album(Vec<SentIn>),
}

impl<T> AnswerIn<T> {
    fn result(self, call: &str) -> Result<T, BotError> {
        if self.ok {
            return self.result.ok_or_else(|| BotError::Unreadable {
                call: call.to_owned(),
                reason: "an answer without a result".to_owned(),
            });
        }

        let call = call.to_owned();
        if let Some(seconds) = self.parameters.and_then(|parameters| parameters.retry_after) {
            return Err(BotError::Flooded {
                call,
                retry_after: Duration::from_secs(seconds),
            });
        }

        let description = self.description.unwrap_or_else(|| "no reason given".to_owned());
        match self.error_code {
            Some(400 | 403) => Err(BotError::Refused { call, description }),
            Some(_) | None => Err(BotError::Unserved { call, description }),
        }
    }
}

impl ShownIn {
    fn message_ids(self) -> Vec<MessageId> {
        match self {
            ShownIn::Photo(sent) => vec![sent.message_id],
            ShownIn::Album(album) => album.into_iter().map(|sent| sent.message_id).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;
    use crate::messages::Button;
    use crate::pages::{Block, Checklist, Span, Task};

    #[test]
    fn a_bot_is_the_account_its_token_names_before_the_colon() {
        let ids = [
            Bot::new("123456:secret").id(),
            Bot::new("no account named").id(),
        ];

        assert_eq!(ids, [Some(UserId::new(123456)), None]);
    }

    #[test]
    fn a_refusal_for_good_is_told_from_a_wait_and_from_an_outage() {
        let answers = [
            json!({"ok": true, "result": true}),
            json!({"ok": false, "error_code": 400, "description": "Bad Request: chat not found"}),
            json!({"ok": false, "error_code": 401, "description": "Unauthorized"}),
            json!({
                "ok": false,
                "error_code": 429,
                "description": "Too Many Requests: retry after 5",
                "parameters": {"retry_after": 5}
            }),
        ];

        let read = answers
            .map(|answer| serde_json::from_value::<AnswerIn<bool>>(answer).unwrap())
            .map(|answer| answer.result("sendMessage").map_err(|error| error.to_string()));

        assert_eq!(
            read,
            [
                Ok(true),
                Err(
                    "Telegram refused the bot's sendMessage: Bad Request: chat not found"
                        .to_owned()
                ),
                Err("Telegram can't take the bot's sendMessage now: Unauthorized".to_owned()),
                Err("Telegram asks the bot to wait 5 s before its next sendMessage".to_owned()),
            ]
        );
    }

    #[tokio::test]
    #[ignore = "sends to a real chat: TELEGRAM_BOT_TOKEN and TELEGRAM_CHAT name the bot and the chat"]
    async fn the_live_bot_sends_a_page_with_photos_and_buttons_reacts_to_it_and_edits_it() {
        let bot = Bot::new(&std::env::var("TELEGRAM_BOT_TOKEN").unwrap());
        let chat = ChatId::new(std::env::var("TELEGRAM_CHAT").unwrap().parse().unwrap());
        let mut png = Vec::new();
        image::RgbImage::from_pixel(320, 240, image::Rgb([200, 60, 60]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let photo = Upload::new("photo.png", "image/png", png);

        let checklist = Checklist::new(vec![
            Task::new("Big shop: 4 found", true),
            Task::new("Small shop", false),
        ])
        .unwrap();
        let page = Page::new()
            .with_block(Block::Heading("A test page: it deletes itself".to_owned()))
            .with_block(Block::Checklist(checklist))
            .with_block(Block::Photo(photo.clone()))
            .with_block(Block::Paragraph(vec![
                Span::Bold("900 AED".to_owned()),
                Span::Plain(" in Dubai, ".to_owned()),
                Span::Italic("as the seller says".to_owned()),
                Span::Link {
                    text: "a test".to_owned(),
                    url: "https://example.com/tests/1".to_owned(),
                },
            ]))
            .with_block(Block::Buttons(vec![
                Button::open("Open", "https://example.com/listing/7"),
                Button::press("✅", "fits:7"),
            ]))
            .with_block(Block::Fold {
                summary: "The others".to_owned(),
                blocks: vec![Block::Photo(photo), Block::plain("Too dear")],
            })
            .with_block(Block::Divider)
            .with_block(Block::Footer("2 places".to_owned()));
        let stopped = Page::new().with_block(Block::plain("A test page: stopped"));

        let sent = bot.send_page(chat, &page).await.unwrap();
        let reacted = bot.react(chat, sent, "👀").await;
        let edited = bot.edit_page(chat, sent, &stopped).await;
        let edited_again = bot.edit_page(chat, sent, &stopped).await;
        bot.delete(chat, sent).await.unwrap();

        assert_eq!([reacted, edited, edited_again], [Ok(()), Ok(()), Ok(())]);
    }

    #[tokio::test]
    #[ignore = "sends to a real chat: TELEGRAM_BOT_TOKEN and TELEGRAM_CHAT name the bot and the chat"]
    async fn the_live_bot_sends_a_card_changes_its_buttons_and_sends_a_photo_and_an_album() {
        let bot = Bot::new(&std::env::var("TELEGRAM_BOT_TOKEN").unwrap());
        let chat = ChatId::new(std::env::var("TELEGRAM_CHAT").unwrap().parse().unwrap());
        let photos = [[200, 60, 60], [60, 160, 60], [60, 60, 200]].map(|colour| {
            let mut png = Vec::new();
            image::RgbImage::from_pixel(320, 240, image::Rgb(colour))
                .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();

            Upload::new("photo.png", "image/png", png)
        });
        let card_buttons = Buttons::new().with_row(vec![
            Button::open("Open", "https://example.com/listing/7"),
            Button::press("✅", "fits:7"),
            Button::press("❌", "misses:7"),
        ]);
        let marked = Buttons::new().with_row(vec![Button::press("✅ Fits", "noop")]);

        let card = Text::new("A test card from libs/telegram-bot: it deletes itself")
            .with_buttons(card_buttons);
        let card = bot.send_text(chat, &card).await.unwrap();
        bot.set_buttons(chat, card, &marked).await.unwrap();
        let marked_again = bot.set_buttons(chat, card, &marked).await;

        let photo =
            Photo::new(photos[0].clone(), "A test photo with a caption").with_buttons(marked);
        let photo = bot.send_photo(chat, &photo).await.unwrap();
        let album = bot.send_album(chat, &photos).await.unwrap();

        let sent = [card, photo].into_iter().chain(album.iter().copied()).collect::<Vec<_>>();
        for message in &sent {
            bot.delete(chat, *message).await.unwrap();
        }
        let deleted_again = bot.delete(chat, card).await;

        assert_eq!(album.len(), 3);
        assert_eq!(marked_again, Ok(()));
        assert_eq!(deleted_again, Ok(()));
    }
}
