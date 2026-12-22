use shopper_domain::batch::{Batch, Write};
use shopper_domain::message::{Message, MessageId};
use shopper_domain::notice::NewNotice;
use shopper_domain::people::{Access, Person};
use shopper_domain::session::{Session, SessionId};
use time::OffsetDateTime;

use crate::buttons::press_button::{PressButton, PressError, Pressed};
use crate::chat::{Chat, ChatError, Heard};
use crate::owner::{Owner, OwnerError};
use crate::repositories::{Batches, CommitError, MessageRepository, PersonRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum HearError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
    #[error(transparent)]
    Press(#[from] PressError),
}

// what the shopper did with what the bot heard
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hearing {
    // a person's words wait for their answer
    Kept(MessageId),
    AskedForWords,
    Pressed(Pressed),
    // someone off the list waits for the owner to let them in, and what they wrote waits with them
    AskedOwner,
    OwnerUnreachable(OwnerError),
    // someone the owner turned away, who is answered no more
    PassedOver,
    LeftGroup,
}

// takes what the bot heard: a person's words wait for their answer, a press is done at once, someone off the list
// asks the owner to be let in, a group is left
pub struct Hear<'a> {
    people: &'a dyn PersonRepository,
    messages: &'a dyn MessageRepository,
    batches: &'a dyn Batches,
    owner: &'a dyn Owner,
    press_button: PressButton<'a>,
    chat: &'a dyn Chat,
    edition: String,
}

impl<'a> Hear<'a> {
    pub fn new(
        people: &'a dyn PersonRepository,
        messages: &'a dyn MessageRepository,
        batches: &'a dyn Batches,
        owner: &'a dyn Owner,
        press_button: PressButton<'a>,
        chat: &'a dyn Chat,
        edition: &str,
    ) -> Self {
        Self {
            people,
            messages,
            batches,
            owner,
            press_button,
            chat,
            edition: edition.to_owned(),
        }
    }

    pub async fn run(&self, heard: &Heard, now: OffsetDateTime) -> Result<Hearing, HearError> {
        let (id, name, username, words, replying_to) = match heard {
            Heard::Message {
                message,
                name,
                username,
                words,
                replying_to,
            } => (
                *message,
                name,
                username.as_deref(),
                words.as_deref(),
                *replying_to,
            ),
            Heard::Press {
                id,
                message,
                button,
            } => {
                let pressed = self.press_button.run(id, *message, *button, now).await?;
                return Ok(Hearing::Pressed(pressed));
            }
            Heard::Group(group) => {
                self.chat.leave(*group).await?;
                return Ok(Hearing::LeftGroup);
            }
        };

        let from = id.person();
        let (person, is_new) = match self.people.find(from).await? {
            Some(person) => (person, false),
            None => {
                let asking = Person::asking(from, name, username, words);
                let mut batch = Batch::new();
                batch.write(Write::NewPerson(asking.clone()));
                match self.batches.commit(&batch).await {
                    Ok(()) => {}
                    Err(CommitError::Store(error)) => return Err(error.into()),
                    Err(
                        CommitError::OutdatedPerson(_)
                        | CommitError::OutdatedSession(_)
                        | CommitError::OutdatedTask(_)
                        | CommitError::OutdatedSearch(_)
                        | CommitError::OutdatedWatch(_),
                    ) => {
                        unreachable!("someone new is kept, or left as they were")
                    }
                }

                (asking, true)
            }
        };

        // words kept while someone waits for the owner are answered once they are let in
        if let (Access::LetIn | Access::Asked, Some(words)) = (person.access(), words) {
            let message = Message::new(id, words).with_replying_to(replying_to);
            self.messages.add(&message).await?;
            self.notice(from, words, now).await?;
        }

        match person.access() {
            Access::LetIn => {}
            Access::TurnedAway => return Ok(Hearing::PassedOver),
            Access::Asked => {
                // asked again each time they write, so an owner who couldn't be reached is asked once they can
                let asked = self.owner.ask_to_let_in(&person).await;

                let told = match (&asked, is_new) {
                    (Ok(()), true) => {
                        "I serve only the people my owner lets in. I've asked them about you, and I'll write as soon as \
                         they answer."
                    }
                    (Ok(()), false) => {
                        "My owner hasn't answered yet. I'll write as soon as they do."
                    }
                    (Err(_), _) => {
                        "I serve only the people my owner lets in, and I can't reach them just now. Write to me again \
                         a little later."
                    }
                };
                self.chat.say(from, told).await?;

                return match asked {
                    Ok(()) => Ok(Hearing::AskedOwner),
                    Err(error) => Ok(Hearing::OwnerUnreachable(error)),
                };
            }
        }

        if words.is_none() {
            self.chat.say(from, "I read only words: say it in a message.").await?;
            return Ok(Hearing::AskedForWords);
        }

        Ok(Hearing::Kept(id))
    }

    async fn notice(
        &self,
        person: shopper_domain::people::TelegramId,
        words: &str,
        now: OffsetDateTime,
    ) -> Result<(), HearError> {
        let session = SessionId::chat(person);
        let mut batch = Batch::new();
        batch.write(Write::NewSession(Session::new_chat(person, &self.edition)));
        batch.write(Write::Notice(NewNotice::new(session, words, true, now)));

        match self.batches.commit(&batch).await {
            Ok(()) => Ok(()),
            Err(CommitError::Store(error)) => Err(error.into()),
            Err(
                CommitError::OutdatedPerson(_)
                | CommitError::OutdatedSession(_)
                | CommitError::OutdatedTask(_)
                | CommitError::OutdatedSearch(_)
                | CommitError::OutdatedWatch(_),
            ) => {
                unreachable!("a batch of a new notice touches no changed row")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::{TelegramId, Verdict};
    use time::macros::datetime;

    use super::*;
    use crate::chat::GroupId;
    use crate::testing::{FakeChat, FakeErrands, FakeMessages, FakeOwner};

    #[tokio::test]
    async fn a_persons_words_are_kept_someone_new_asks_the_owner_and_someone_turned_away_is_passed_over()
     {
        let store = FakeErrands::new();
        let messages = FakeMessages::new();
        let owner = FakeOwner::new();
        let chat = FakeChat::new();
        let mut kept = Batch::new();
        kept.write(Write::NewPerson(Person::new(
            "John Doe",
            TelegramId::new(100),
        )));
        let turned_away = Person::asking(TelegramId::new(400), "Richard Roe", None, None);
        kept.write(Write::NewPerson(
            turned_away.judged(Verdict::TurnAway).unwrap(),
        ));
        store.commit(&kept).await.unwrap();

        let connection = counterparty::placing::port::Connection::new(
            "http://broker.test/".parse().unwrap(),
            counterparty::placing::ids::ClientId::new("shopper".to_owned()),
        );
        let broker = counterparty::placing::testing::FakeBroker::new(connection, Vec::new());
        let press_button = PressButton::new(
            crate::tasks::TaskTables::new(&store, &store, &store, &store, &store),
            &store,
            &store,
            &store,
            &store,
            &chat,
            &broker,
        );
        let hear = Hear::new(
            &store,
            &messages,
            &store,
            &owner,
            press_button,
            &chat,
            "edition",
        );

        let message = |person, number| {
            MessageId::new(
                TelegramId::new(1),
                TelegramId::new(person),
                MessageNumber::new(number),
            )
        };
        let written = |person, number, name: &str, words: Option<&str>| Heard::Message {
            message: message(person, number),
            name: name.to_owned(),
            username: Some("someone".to_owned()),
            words: words.map(str::to_owned),
            replying_to: None,
        };
        let heard = [
            written(100, 1, "John Doe", Some("A grey sofa")),
            written(100, 2, "John Doe", None),
            written(300, 1, "Jane Roe", Some("Hello")),
            written(300, 2, "Jane Roe", Some("A red bike")),
            written(400, 1, "Richard Roe", Some("Hi")),
            Heard::Group(GroupId::new(-500)),
        ];
        let now = datetime!(2026-01-01 10:00 UTC);
        let mut reactions = Vec::new();
        for heard in &heard {
            reactions.push(hear.run(heard, now).await.unwrap());
        }

        let johns = messages.recent(TelegramId::new(100), 10).await.unwrap();
        let janes = messages.recent(TelegramId::new(300), 10).await.unwrap();
        let richards = messages.recent(TelegramId::new(400), 10).await.unwrap();
        let texts = |kept: &[Message]| {
            kept.iter().map(|message| message.text().to_owned()).collect::<Vec<_>>()
        };
        let asked = owner.asked().await;
        let asked =
            asked.iter().map(|person| (person.name(), person.greeting())).collect::<Vec<_>>();

        assert_eq!(
            reactions,
            [
                Hearing::Kept(message(100, 1)),
                Hearing::AskedForWords,
                Hearing::AskedOwner,
                Hearing::AskedOwner,
                Hearing::PassedOver,
                Hearing::LeftGroup
            ]
        );
        assert_eq!(texts(&johns), ["A grey sofa"]);
        assert_eq!(texts(&janes), ["Hello", "A red bike"]);
        assert_eq!(texts(&richards), Vec::<String>::new());
        assert_eq!(
            asked,
            [("Jane Roe", Some("Hello")), ("Jane Roe", Some("Hello"))]
        );
        assert_eq!(
            chat.done().await,
            [
                "to 100: I read only words: say it in a message.",
                "to 300: I serve only the people my owner lets in. I've asked them about you, and I'll write as soon \
                 as they answer.",
                "to 300: My owner hasn't answered yet. I'll write as soon as they do.",
                "left -500",
            ]
        );
    }
}
