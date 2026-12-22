use std::time::Duration;

use operator::Operator;
use shopper_actions::answers::send_answers::{SendAnswers, SendAnswersError};
use shopper_actions::sessions::take_turn::{TakeTurn, Turn};
use shopper_domain::people::Person;
use tokio::sync::Notify;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::timing::Bell;

// how long an answer the bot couldn't send waits before it is tried again
const RETRYING: Duration = Duration::from_secs(60);
// notices that arrive this close to each other are taken in one turn
const GROUPING: Duration = Duration::from_secs(2);

// a person's turns, one at a time: what waits for their chat session is taken in one turn, then sent
pub struct Answering<'a> {
    take_turn: TakeTurn<'a>,
    send_answers: SendAnswers<'a>,
    bell: &'a Bell<'a>,
    operator: &'a dyn Operator,
}

impl<'a> Answering<'a> {
    pub fn new(
        take_turn: TakeTurn<'a>,
        send_answers: SendAnswers<'a>,
        bell: &'a Bell<'a>,
        operator: &'a dyn Operator,
    ) -> Self {
        Self {
            take_turn,
            send_answers,
            bell,
            operator,
        }
    }

    pub async fn run(&self, person: &Person, wake: &Notify) {
        let alarm = Alarm::new(self.operator);

        loop {
            // what was kept goes out first: answers from before a stop, or from while Telegram was away
            match self.send_answers.run(person).await {
                Ok(sent) if sent.is_empty() => {}
                Ok(sent) => info!(person = person.name(), answers = sent.len(), "answered"),
                Err(SendAnswersError::Chat(error)) => {
                    warn!(person = person.name(), %error, "a person's answer waits for the next try");
                }
                Err(SendAnswersError::Store(error)) => {
                    warn!(person = person.name(), %error, "a person's answers can't be read or kept yet");
                }
            }

            // a stop lets the turn under way finish and its answer go out, and starts no other
            if self.bell.is_stopping() {
                return;
            }

            let turn = match self.take_turn.run(person, self.bell.now()).await {
                Ok(turn) => turn,
                Err(error) => {
                    warn!(person = person.name(), %error, "a person's turn can't be taken yet");
                    self.bell.pause(RETRYING).await;
                    continue;
                }
            };
            match turn {
                Turn::Idle => {
                    tokio::select! {
                        _ = wake.notified() => {
                            self.bell.pause(GROUPING).await;
                        }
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
                Turn::Unkept(reason) => {
                    warn!(person = person.name(), %reason, "a turn stopped at a step it couldn't keep");
                    self.bell.pause(RETRYING).await;
                }
            }
        }
    }
}
