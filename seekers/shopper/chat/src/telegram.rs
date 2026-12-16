use std::time::Duration;

use async_trait::async_trait;
use shopper_actions::chat::{Chat, ChatError, GroupId, Heard, Photo, PressId};
use shopper_domain::card::{Card, CardFace};
use shopper_domain::judgment::Mark;
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;
use telegram_bot::bot::{Bot, BotError};
use telegram_bot::ids::{ChatId, MessageId, PressId as BotPressId, UpdateId};
use telegram_bot::messages::{Button, Buttons, Photo as BotPhoto, Text, Upload};
use telegram_bot::updates::{ChatKind, Event};
use tracing::warn;

// what a press of each of a card's buttons carries back
const LIKED: &str = "liked";
const DISLIKED: &str = "disliked";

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
                            replying_to: message
                                .replying_to()
                                .map(|replied| MessageNumber::new(replied.value())),
                        }),
                        ChatKind::Group | ChatKind::Channel => {
                            heard.push(Heard::Group(GroupId::new(chat.id().value())));
                        }
                    }
                }
                Event::Added(chat) => heard.push(Heard::Group(GroupId::new(chat.id().value()))),
                // a person's chat with the bot has their own id, and a card is found by its chat
                Event::Press(press) => {
                    let mark = match press.data() {
                        LIKED => Mark::Liked,
                        DISLIKED => Mark::Disliked,
                        other => {
                            warn!(data = other, "the bot passed over a button it doesn't know");
                            continue;
                        }
                    };

                    heard.push(Heard::Press {
                        id: PressId::new(press.id().as_str()),
                        from: TelegramId::new(press.chat().value()),
                        card: MessageNumber::new(press.message().value()),
                        mark,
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

// what the shopper says and shows through its bot, as plain text with buttons
pub struct TelegramChat {
    bot: Bot,
}

impl TelegramChat {
    pub fn new(bot: Bot) -> Self {
        Self { bot }
    }

    // what changed comes first, then the item and why it fits, which is cut first when it all runs long
    pub fn words(face: &CardFace) -> String {
        let lines = [face.change(), Some(face.title()), Some(face.reason())];

        lines.into_iter().flatten().collect::<Vec<_>>().join("\n\n")
    }

    // both stay under a pressed card, the pressed one in brackets, so its person can change their mind
    pub fn buttons(face: &CardFace, pressed: Option<Mark>) -> Buttons {
        let (liked, disliked) = match pressed {
            None => ("✅", "❌"),
            Some(Mark::Liked) => ("[ ✅ ]", "❌"),
            Some(Mark::Disliked) => ("✅", "[ ❌ ]"),
        };
        let open = face.url().map(|url| Button::open("Open", url));
        let presses = [
            Button::press(liked, LIKED),
            Button::press(disliked, DISLIKED),
        ];

        Buttons::new().with_row(open.into_iter().chain(presses).collect())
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
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError> {
        self.bot
            .send_text(ChatId::new(to.value()), &Text::new(text))
            .await
            .map_err(|error| Self::trouble("say a line", error))?;

        Ok(())
    }

    async fn show(
        &self,
        to: TelegramId,
        face: &CardFace,
        photo: Option<&Photo>,
    ) -> Result<MessageNumber, ChatError> {
        let chat = ChatId::new(to.value());
        let words = Self::words(face);
        let buttons = Self::buttons(face, None);

        let sent = match photo {
            Some(photo) => {
                let file = Upload::new(photo.name(), photo.media_type(), photo.bytes().to_vec());
                let photo = BotPhoto::new(file, &words).with_buttons(buttons);

                self.bot.send_photo(chat, &photo).await
            }
            None => self.bot.send_text(chat, &Text::new(&words).with_buttons(buttons)).await,
        };
        let number = sent.map_err(|error| Self::trouble("show an item", error))?;

        Ok(MessageNumber::new(number.value()))
    }

    async fn mark(&self, card: &Card, mark: Mark) -> Result<(), ChatError> {
        let chat = ChatId::new(card.person().value());
        let message = MessageId::new(card.number().value());

        self.bot
            .set_buttons(chat, message, &Self::buttons(card.face(), Some(mark)))
            .await
            .map_err(|error| Self::trouble("mark a card", error))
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

#[cfg(test)]
mod tests {
    use telegram_bot::messages::Action;

    use super::*;

    #[test]
    fn a_card_tells_what_changed_first_and_its_buttons_what_was_pressed() {
        let plain = CardFace::new("Grey sofa", "Grey, as you asked", None, None);
        let cheaper = CardFace::new(
            "Grey sofa",
            "Still grey",
            Some("Down to 400 AED"),
            Some("https://shop.test/sofa-1"),
        );

        let buttons = [
            TelegramChat::buttons(&plain, None),
            TelegramChat::buttons(&cheaper, Some(Mark::Disliked)),
        ]
        .map(|buttons| {
            buttons.rows()[0]
                .iter()
                .map(|button| match button.action() {
                    Action::Open { url } => format!("{} opens {url}", button.text()),
                    Action::Press { data } => format!("{} tells {data}", button.text()),
                })
                .collect::<Vec<_>>()
        });

        assert_eq!(
            [&plain, &cheaper].map(TelegramChat::words),
            [
                "Grey sofa\n\nGrey, as you asked",
                "Down to 400 AED\n\nGrey sofa\n\nStill grey",
            ]
        );
        assert_eq!(buttons[0], ["✅ tells liked", "❌ tells disliked"]);
        assert_eq!(
            buttons[1],
            [
                "Open opens https://shop.test/sofa-1",
                "✅ tells liked",
                "[ ❌ ] tells disliked",
            ]
        );
    }
}
