use std::time::Duration;

use operator::Operator;
use shopper_actions::agent::Agent;
use shopper_actions::answers::send_answers::{SendAnswers, SendAnswersError};
use shopper_actions::answers::take_turn::{TakeTurn, Turn};
use shopper_actions::chat::Chat;
use shopper_actions::repositories::{AnswerRepository, MessageRepository};
use shopper_domain::people::Person;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::error::Error;

// how long an answer the bot couldn't send waits before it is tried again
const RETRYING: Duration = Duration::from_secs(60);

// a person's turns, one at a time: all they wrote since their last answer is answered in one, then sent
pub struct Answering<'a> {
    messages: &'a dyn MessageRepository,
    answers: &'a dyn AnswerRepository,
    chat: &'a dyn Chat,
    agent: &'a dyn Agent,
    operator: Option<&'a dyn Operator>,
}

impl<'a> Answering<'a> {
    pub fn new(
        messages: &'a dyn MessageRepository,
        answers: &'a dyn AnswerRepository,
        chat: &'a dyn Chat,
        agent: &'a dyn Agent,
        operator: Option<&'a dyn Operator>,
    ) -> Self {
        Self {
            messages,
            answers,
            chat,
            agent,
            operator,
        }
    }

    pub async fn run(
        &self,
        person: &Person,
        wake: &Notify,
        stopping: &CancellationToken,
    ) -> Result<(), Error> {
        // the operator hears once that the agent fails, and again only after it has answered
        let mut excusing = false;

        loop {
            // what was kept goes out first: answers from before a stop, or from while Telegram was away
            match SendAnswers::new(self.answers, self.chat).run(person).await {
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

            let taken = TakeTurn::new(self.messages, self.answers, self.agent).run(person).await;
            let turn = match taken {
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
                Turn::Answered(_) => excusing = false,
                Turn::Excused(_, error) => {
                    warn!(person = person.name(), %error, "the agent failed, and the person was asked to write again");

                    if !excusing && let Some(operator) = self.operator {
                        let told = operator
                            .tell(&format!(
                                "The shopper's agent failed to answer {}, who was asked to write again: {error}",
                                person.name()
                            ))
                            .await;

                        if let Err(not_told) = told {
                            warn!(error = %not_told, "the operator can't be told the agent fails");
                        }
                    }
                    excusing = true;
                }
            }
        }
    }
}
