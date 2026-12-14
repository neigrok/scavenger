use shopper_domain::message::Message;
use shopper_domain::people::Person;

use crate::chat::{Chat, ChatError};
use crate::repositories::{MessageRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum AnswerError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// answers what a person wrote since their last answer, all of it at once: for now, that the shopper is starting
pub struct Answer<'a> {
    messages: &'a dyn MessageRepository,
    chat: &'a dyn Chat,
}

impl<'a> Answer<'a> {
    pub fn new(messages: &'a dyn MessageRepository, chat: &'a dyn Chat) -> Self {
        Self { messages, chat }
    }

    pub async fn run(&self, person: &Person) -> Result<Vec<Message>, AnswerError> {
        let waiting = self.messages.waiting(person.telegram()).await?;
        if waiting.is_empty() {
            return Ok(waiting);
        }

        let answer = format!(
            "Hi {}! I'm the shopper, and I'm only starting: soon you'll tell me what you want, and I'll look \
             for it.",
            person.name()
        );
        self.chat.say(person.telegram(), &answer).await?;

        let answered = waiting.into_iter().map(Message::answered).collect::<Vec<_>>();
        self.messages.put_all(&answered).await?;

        Ok(answered)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::{People, TelegramId};

    use super::*;
    use crate::chat::Heard;
    use crate::messages::hear::Hear;
    use crate::testing::{FakeChat, FakeMessages};

    fn written(number: i64, words: &str) -> Heard {
        Heard::Message {
            from: TelegramId::new(100),
            number: MessageNumber::new(number),
            words: Some(words.to_owned()),
        }
    }

    #[tokio::test]
    async fn a_persons_messages_are_answered_once_however_often_telegram_sends_them() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let people = People::new(vec![john.clone()]).unwrap();
        let messages = FakeMessages::new();
        let chat = FakeChat::new();
        let hear = Hear::new(&people, &messages, &chat);
        let answer = Answer::new(&messages, &chat);

        hear.run(&written(1, "A grey sofa")).await.unwrap();
        hear.run(&written(2, "Under 500 AED")).await.unwrap();
        hear.run(&written(1, "A grey sofa")).await.unwrap();
        let first = answer.run(&john).await.unwrap();

        // what the bot took but didn't confirm comes again after a restart
        hear.run(&written(2, "Under 500 AED")).await.unwrap();
        let second = answer.run(&john).await.unwrap();

        let first = first.iter().map(|message| message.number().value()).collect::<Vec<_>>();
        assert_eq!(first, [1, 2]);
        assert_eq!(second, []);
        assert_eq!(
            chat.done(),
            [
                "to 100: Hi John Doe! I'm the shopper, and I'm only starting: soon you'll tell me what you want, \
                 and I'll look for it."
            ]
        );
    }
}
