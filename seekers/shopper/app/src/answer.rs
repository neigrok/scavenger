use std::time::Duration;

use operator::Operator;
use shopper_actions::answers::send_answers::{SendAnswers, SendAnswersError};
use shopper_actions::answers::take_turn::{TakeTurn, Turn};
use shopper_domain::people::Person;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;

// how long an answer the bot couldn't send waits before it is tried again
const RETRYING: Duration = Duration::from_secs(60);

// a person's turns, one at a time: all they wrote since their last answer is answered in one, then sent
pub struct Answering<'a> {
    take_turn: TakeTurn<'a>,
    send_answers: SendAnswers<'a>,
    operator: Option<&'a dyn Operator>,
    // told after each turn, which may have changed the person's requests
    requests_changed: &'a Notify,
}

impl<'a> Answering<'a> {
    pub fn new(
        take_turn: TakeTurn<'a>,
        send_answers: SendAnswers<'a>,
        operator: Option<&'a dyn Operator>,
        requests_changed: &'a Notify,
    ) -> Self {
        Self {
            take_turn,
            send_answers,
            operator,
            requests_changed,
        }
    }

    pub async fn run(
        &self,
        person: &Person,
        wake: &Notify,
        stopping: &CancellationToken,
    ) -> Result<(), Error> {
        let mut alarm = Alarm::new(self.operator);

        loop {
            // what was kept goes out first: answers from before a stop, or from while Telegram was away
            match self.send_answers.run(person).await {
                Ok(sent) if sent.is_empty() => {}
                Ok(sent) => info!(person = person.name(), answers = sent.len(), "answered"),
                Err(SendAnswersError::Chat(error)) => {
                    warn!(person = person.name(), %error, "a person's answer waits for the next try");
                }
                Err(SendAnswersError::Store(error)) => {
                    stopping.cancel();
                    return Err(error.into());
                }
            }

            // a stop lets the turn under way finish and its answer go out, and starts no other
            if stopping.is_cancelled() {
                return Ok(());
            }

            let turn = match self.take_turn.run(person).await {
                Ok(turn) => turn,
                Err(error) => {
                    stopping.cancel();
                    return Err(error.into());
                }
            };

            match turn {
                Turn::Idle => {
                    tokio::select! {
                        _ = wake.notified() => {}
                        _ = tokio::time::sleep(RETRYING) => {}
                        _ = stopping.cancelled() => {}
                    }
                }
                Turn::Answered(_) => {
                    self.requests_changed.notify_one();
                    alarm.clear();
                }
                Turn::Excused(_, error) => {
                    // a turn that failed may have changed a request before it did
                    self.requests_changed.notify_one();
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
    use futures_util::FutureExt;
    use operator::testing::FakeOperator;
    use shopper_actions::agent::AgentError;
    use shopper_actions::repositories::MessageRepository;
    use shopper_actions::testing::{
        FakeAgent, FakeAnswers, FakeCards, FakeChat, FakeJudgments, FakeMessages, FakeRequests,
    };
    use shopper_domain::message::{Message, MessageNumber};
    use shopper_domain::people::TelegramId;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn each_turn_has_its_requests_sent_and_the_operator_hears_once_that_the_agent_fails() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cards = FakeCards::new();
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
        let requests_changed = Notify::new();
        let stopping = CancellationToken::new();
        let answering = Answering::new(
            TakeTurn::new(&messages, &answers, &requests, &judgments, &cards, &agent),
            SendAnswers::new(&answers, &chat),
            Some(&operator),
            &requests_changed,
        );

        let writing = async {
            let mut changed = Vec::new();
            for number in 1..=4 {
                let sofa = Message::new(john.telegram(), MessageNumber::new(number), "A sofa");
                messages.add(&sofa).await.unwrap();
                wake.notify_one();
                tokio::time::sleep(Duration::from_secs(1)).await;
                changed.push(requests_changed.notified().now_or_never().is_some());
            }
            stopping.cancel();

            changed
        };
        let (answered, changed) = tokio::join!(answering.run(&john, &wake, &stopping), writing);

        let excuse =
            "to 100: Sorry, I can't answer just now. Please write again in a little while.";
        let trouble = "The shopper's agent failed to answer John Doe, who was asked to write again: \
                       the agent's turn failed: the model is away";
        assert!(answered.is_ok());
        assert_eq!(changed, [true, true, true, true]);
        assert_eq!(
            chat.done().await,
            [excuse, excuse, "to 100: Which colour?", excuse]
        );
        assert_eq!(*operator.told.lock().await, [trouble, trouble]);
    }
}
