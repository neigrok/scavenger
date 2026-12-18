use std::time::Duration;

use operator::Operator;
use shopper_actions::answers::send_answers::{SendAnswers, SendAnswersError};
use shopper_actions::answers::take_turn::{TakeTurn, Turn};
use shopper_domain::people::Person;
use tokio::sync::Notify;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;
use crate::timing::Bell;

// how long an answer the bot couldn't send waits before it is tried again
const RETRYING: Duration = Duration::from_secs(60);

// a person's turns, one at a time: all they wrote since their last answer is answered in one, then sent
pub struct Answering<'a> {
    take_turn: TakeTurn<'a>,
    send_answers: SendAnswers<'a>,
    bell: &'a Bell<'a>,
    operator: Option<&'a dyn Operator>,
}

impl<'a> Answering<'a> {
    pub fn new(
        take_turn: TakeTurn<'a>,
        send_answers: SendAnswers<'a>,
        bell: &'a Bell<'a>,
        operator: Option<&'a dyn Operator>,
    ) -> Self {
        Self {
            take_turn,
            send_answers,
            bell,
            operator,
        }
    }

    pub async fn run(&self, person: &Person, wake: &Notify) -> Result<(), Error> {
        let alarm = Alarm::new(self.operator);

        loop {
            // what was kept goes out first: answers from before a stop, or from while Telegram was away
            match self.send_answers.run(person).await {
                Ok(sent) if sent.is_empty() => {}
                Ok(sent) => info!(person = person.name(), answers = sent.len(), "answered"),
                Err(SendAnswersError::Chat(error)) => {
                    warn!(person = person.name(), %error, "a person's answer waits for the next try");
                }
                Err(SendAnswersError::Store(error)) => return Err(error.into()),
            }

            // a stop lets the turn under way finish and its answer go out, and starts no other
            if self.bell.is_stopping() {
                return Ok(());
            }

            match self.take_turn.run(person).await? {
                Turn::Idle => {
                    tokio::select! {
                        _ = wake.notified() => {}
                        _ = self.bell.pause(RETRYING) => {}
                    }
                }
                Turn::Answered(_) => alarm.clear(),
                Turn::Excused(_, error) => {
                    warn!(person = person.name(), %error, "the agent failed, and the person was asked to write again");

                    let trouble = format!(
                        "The shopper's agent failed to answer {}, who was asked to write again: {error}",
                        person.name()
                    );
                    alarm.raise(&trouble).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use operator::testing::FakeOperator;
    use shopper_actions::agent::AgentError;
    use shopper_actions::repositories::MessageRepository;
    use shopper_actions::testing::{FakeAgent, FakeAnswers, FakeChat, FakeErrands, FakeMessages};
    use shopper_domain::message::{Message, MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::timing::SystemClock;

    #[tokio::test(start_paused = true)]
    async fn a_person_is_answered_once_woken_and_the_operator_hears_once_that_the_agent_fails() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let errands = FakeErrands::new();
        let chat = FakeChat::new();
        let lost = || AgentError::new("the model is away");
        let agent = FakeAgent::new(vec![
            Err(lost()),
            Err(lost()),
            Ok("Which colour?".to_owned()),
            Err(lost()),
        ]);
        let operator = FakeOperator::default();
        let wake = Notify::new();
        let stopping = CancellationToken::new();
        let bell = Bell::new(&SystemClock, &stopping);
        let take_turn = TakeTurn::new(&messages, &answers, &errands, &errands, &errands, &agent);
        let send_answers = SendAnswers::new(&answers, &chat);
        let answering = Answering::new(take_turn, send_answers, &bell, Some(&operator));

        let writing = async {
            for number in 1..=4 {
                let number = MessageNumber::new(number);
                let sofa = Message::new(
                    MessageId::new(TelegramId::new(1), john.telegram(), number),
                    "A sofa",
                );
                messages.add(&sofa).await.unwrap();
                wake.notify_one();
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            stopping.cancel();
        };
        let (answered, ()) = tokio::join!(answering.run(&john, &wake), writing);

        let excuse =
            "to 100: Sorry, I can't answer just now. Please write again in a little while.";
        let trouble = "The shopper's agent failed to answer John Doe, who was asked to write again: \
                       the agent's turn failed: the model is away";
        assert!(answered.is_ok());
        assert_eq!(
            chat.done().await,
            [excuse, excuse, "to 100: Which colour?", excuse]
        );
        assert_eq!(*operator.told.lock().await, [trouble, trouble]);
    }
}
