use shopper_domain::answer::Answer;
use shopper_domain::people::Person;
use tracing::warn;

use crate::chat::{Chat, ChatError};
use crate::repositories::{AnswerRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum SendAnswersError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// sends a person the answers kept for them, oldest first: a reaction on the message answered, in place of the one it
// was seen with, then the words. One the bot can't send waits, with those after it, and one the chat refuses for good
// is passed
pub struct SendAnswers<'a> {
    answers: &'a dyn AnswerRepository,
    chat: &'a dyn Chat,
}

impl<'a> SendAnswers<'a> {
    pub fn new(answers: &'a dyn AnswerRepository, chat: &'a dyn Chat) -> Self {
        Self { answers, chat }
    }

    pub async fn run(&self, person: &Person) -> Result<Vec<Answer>, SendAnswersError> {
        let unsent = self.answers.unsent(person.telegram()).await?;
        let mut sent = Vec::new();

        for answer in unsent {
            if let Some(reaction) = answer.reaction() {
                match self.chat.react(answer.answering(), reaction).await {
                    Ok(()) => {}
                    Err(error @ ChatError::Refused { .. }) if !answer.has_words() => {
                        warn!(person = person.name(), %error, "an answer is given up, and the next one is sent");
                        self.answers.put(&answer.refused()).await?;
                        continue;
                    }
                    Err(error @ ChatError::Refused { .. }) => {
                        warn!(person = person.name(), %error, "a reaction is given up, and its words are sent");
                    }
                    Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                        return Err(error.into());
                    }
                }
            }

            if !answer.has_words() {
                let answer = answer.sent(None);
                self.answers.put(&answer).await?;
                sent.push(answer);
                continue;
            }

            let message = match self
                .chat
                .reply(person.telegram(), answer.text(), answer.answering())
                .await
            {
                Ok(message) => message,
                Err(error @ ChatError::Refused { .. }) => {
                    warn!(person = person.name(), %error, "an answer is given up, and the next one is sent");
                    self.answers.put(&answer.refused()).await?;
                    continue;
                }
                Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                    return Err(error.into());
                }
            };

            let answer = answer.sent(Some(message));
            self.answers.put(&answer).await?;
            sent.push(answer);
        }

        Ok(sent)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::answer::{Delivery, Reaction};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;

    use super::*;
    use crate::testing::{FakeAnswers, FakeChat};

    #[tokio::test]
    async fn an_answer_reacts_then_speaks_waits_while_the_bot_cant_send_it_and_is_passed_once_refused()
     {
        let john = Person::new("John Doe", TelegramId::new(100));
        let answers = FakeAnswers::new();
        let chat = FakeChat::new();
        chat.fail_next(ChatError::Unavailable {
            doing: "say a line".to_owned(),
            reason: "Telegram is away".to_owned(),
        })
        .await;
        chat.fail_next(ChatError::Refused {
            doing: "say a line".to_owned(),
            reason: "too long".to_owned(),
        })
        .await;
        let send = SendAnswers::new(&answers, &chat);

        let message = |number| {
            MessageId::new(
                TelegramId::new(1),
                john.telegram(),
                MessageNumber::new(number),
            )
        };
        let thanks = Answer::new(message(3), "").with_reaction(Some(Reaction::Glad));
        let grey = Answer::new(message(4), "Grey it is").with_reaction(Some(Reaction::Done));
        answers.add(&Answer::new(message(1), "Which sofa?")).await.unwrap();
        answers.add(&Answer::new(message(2), "Which colour?")).await.unwrap();
        answers.add(&thanks).await.unwrap();
        answers.add(&grey).await.unwrap();

        let away = send.run(&john).await.map_err(|error| error.to_string());
        let sent = send.run(&john).await.unwrap();
        let again = send.run(&john).await.unwrap();

        let sent = sent.iter().map(|answer| (answer.text(), answer.delivery())).collect::<Vec<_>>();
        assert_eq!(
            away,
            Err("the bot can't say a line: Telegram is away".to_owned())
        );
        assert_eq!(
            sent,
            [
                ("Which colour?", Delivery::Sent(Some(message(501)))),
                ("", Delivery::Sent(None)),
                ("Grey it is", Delivery::Sent(Some(message(502)))),
            ]
        );
        assert_eq!(again, []);
        assert_eq!(
            chat.done().await,
            [
                "to 100 (reply to 2): Which colour?",
                "❤ on 3 of 100",
                "👌 on 4 of 100",
                "to 100 (reply to 4): Grey it is"
            ]
        );
    }
}
