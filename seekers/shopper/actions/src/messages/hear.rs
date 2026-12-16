use shopper_domain::message::Message;
use shopper_domain::people::{People, TelegramId};

use crate::cards::press_card::{PressCard, PressCardError, Pressed};
use crate::chat::{Chat, ChatError, Heard};
use crate::repositories::{MessageRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum HearError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
    #[error(transparent)]
    Press(#[from] PressCardError),
}

// what the shopper did with what the bot heard
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    // a person's words wait for their answer
    Kept(TelegramId),
    AskedForWords,
    Pressed(Pressed),
    ToldTheirId,
    LeftGroup,
}

// takes what the bot heard: a person's words wait for their answer, a press is their judgment at once, anyone else is
// told their id, a group is left
pub struct Hear<'a> {
    people: &'a People,
    messages: &'a dyn MessageRepository,
    press_card: PressCard<'a>,
    chat: &'a dyn Chat,
}

impl<'a> Hear<'a> {
    pub fn new(
        people: &'a People,
        messages: &'a dyn MessageRepository,
        press_card: PressCard<'a>,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            people,
            messages,
            press_card,
            chat,
        }
    }

    pub async fn run(&self, heard: &Heard) -> Result<Reaction, HearError> {
        let (from, number, words, replying_to) = match heard {
            Heard::Message {
                from,
                number,
                words,
                replying_to,
            } => (*from, *number, words, *replying_to),
            Heard::Press {
                id,
                from,
                card,
                mark,
            } => {
                let pressed = self.press_card.run(id, *from, *card, *mark).await?;
                return Ok(Reaction::Pressed(pressed));
            }
            Heard::Group(group) => {
                self.chat.leave(*group).await?;
                return Ok(Reaction::LeftGroup);
            }
        };

        let Some(person) = self.people.find(from) else {
            let told = format!(
                "I work only for the people on my list. Your Telegram id is {from}: send it to whoever runs me, \
                 to be added."
            );
            self.chat.say(from, &told).await?;
            return Ok(Reaction::ToldTheirId);
        };

        let Some(words) = words else {
            self.chat.say(from, "I read only words: say it in a message.").await?;
            return Ok(Reaction::AskedForWords);
        };

        let message = Message::new(person.telegram(), number, words).with_replying_to(replying_to);
        self.messages.add(&message).await?;

        Ok(Reaction::Kept(person.telegram()))
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::Person;

    use super::*;
    use crate::chat::GroupId;
    use crate::testing::{FakeCards, FakeChat, FakeJudgments, FakeMessages};

    #[tokio::test]
    async fn a_persons_words_are_kept_and_anyone_else_is_told_their_id_or_left() {
        let people = People::new(vec![Person::new("John Doe", TelegramId::new(100))]).unwrap();
        let messages = FakeMessages::new();
        let chat = FakeChat::new();
        let cards = FakeCards::new();
        let judgments = FakeJudgments::new();
        let press_card = PressCard::new(&cards, &judgments, &chat);
        let hear = Hear::new(&people, &messages, press_card, &chat);

        let heard = [
            Heard::Message {
                from: TelegramId::new(100),
                number: MessageNumber::new(1),
                words: Some("A grey sofa".to_owned()),
                replying_to: None,
            },
            Heard::Message {
                from: TelegramId::new(100),
                number: MessageNumber::new(2),
                words: None,
                replying_to: None,
            },
            Heard::Message {
                from: TelegramId::new(300),
                number: MessageNumber::new(1),
                words: Some("Hello".to_owned()),
                replying_to: None,
            },
            Heard::Group(GroupId::new(-500)),
        ];
        let mut reactions = Vec::new();
        for heard in &heard {
            reactions.push(hear.run(heard).await.unwrap());
        }

        let kept = messages.recent(TelegramId::new(100), 10).await.unwrap();
        let kept = kept.iter().map(Message::text).collect::<Vec<_>>();

        assert_eq!(
            reactions,
            [
                Reaction::Kept(TelegramId::new(100)),
                Reaction::AskedForWords,
                Reaction::ToldTheirId,
                Reaction::LeftGroup
            ]
        );
        assert_eq!(kept, ["A grey sofa"]);
        assert_eq!(
            chat.done().await,
            [
                "to 100: I read only words: say it in a message.",
                "to 300: I work only for the people on my list. Your Telegram id is 300: send it to whoever runs \
                 me, to be added.",
                "left -500",
            ]
        );
    }
}
