use shopper_domain::answer::Answer;
use shopper_domain::people::Person;

use crate::chat::{Chat, ChatError};
use crate::repositories::{AnswerRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum SendAnswersError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// sends a person the answers kept for them, oldest first; one the bot can't send waits, with those after it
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
            self.chat.say(person.telegram(), answer.text()).await?;

            let answer = answer.sent();
            self.answers.put(&answer).await?;
            sent.push(answer);
        }

        Ok(sent)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;

    use super::*;
    use crate::testing::{FakeAnswers, FakeChat};

    #[tokio::test]
    async fn an_answer_goes_out_once_and_one_the_bot_cant_send_waits_for_the_next_try() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let answers = FakeAnswers::new();
        let chat = FakeChat::refusing(1);
        let send = SendAnswers::new(&answers, &chat);

        answers
            .add(&Answer::new(
                john.telegram(),
                MessageNumber::new(2),
                "Which colour?",
            ))
            .await
            .unwrap();
        answers
            .add(&Answer::new(
                john.telegram(),
                MessageNumber::new(4),
                "Grey it is",
            ))
            .await
            .unwrap();

        let refused = send.run(&john).await.map_err(|error| error.to_string());
        let sent = send.run(&john).await.unwrap();
        let again = send.run(&john).await.unwrap();

        let sent = sent.iter().map(Answer::text).collect::<Vec<_>>();
        assert_eq!(
            refused,
            Err("the bot can't say a line: the chat refused".to_owned())
        );
        assert_eq!(sent, ["Which colour?", "Grey it is"]);
        assert_eq!(again, []);
        assert_eq!(
            chat.done().await,
            ["to 100: Which colour?", "to 100: Grey it is"]
        );
    }
}
