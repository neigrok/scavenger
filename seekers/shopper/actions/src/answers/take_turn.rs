use shopper_domain::answer::Answer;
use shopper_domain::people::Person;
use shopper_domain::transcript::Transcript;

use crate::agent::{Agent, AgentError, Briefing};
use crate::repositories::{AnswerRepository, MessageRepository, RequestRepository, StoreError};

// what a turn came to; either answer is kept, to be sent
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    // nothing waited for an answer
    Idle,
    Answered(Answer),
    // the agent failed, so the person is asked to write again
    Excused(Answer, AgentError),
}

// answers in one turn of the agent all a person wrote since their last answer
pub struct TakeTurn<'a> {
    messages: &'a dyn MessageRepository,
    answers: &'a dyn AnswerRepository,
    requests: &'a dyn RequestRepository,
    agent: &'a dyn Agent,
}

impl<'a> TakeTurn<'a> {
    pub fn new(
        messages: &'a dyn MessageRepository,
        answers: &'a dyn AnswerRepository,
        requests: &'a dyn RequestRepository,
        agent: &'a dyn Agent,
    ) -> Self {
        Self {
            messages,
            answers,
            requests,
            agent,
        }
    }

    pub async fn run(&self, person: &Person) -> Result<Turn, StoreError> {
        let messages = self.messages.recent(person.telegram(), Transcript::SHOWN).await?;
        let answers = self.answers.recent(person.telegram(), Transcript::SHOWN).await?;
        let transcript = Transcript::new(messages, answers);

        let waiting = transcript.waiting();
        let (Some(first), Some(newest)) = (waiting.first(), waiting.last()) else {
            return Ok(Turn::Idle);
        };

        let requests = self.requests.live(person.telegram()).await?;
        let briefing = Briefing::new(person, transcript.lines(), first.number(), &requests);

        match self.agent.take_turn(&briefing).await {
            Ok(said) => {
                let answer = Answer::new(person.telegram(), newest.number(), &said);
                self.answers.add(&answer).await?;

                Ok(Turn::Answered(answer))
            }
            Err(error) => {
                let excuse =
                    "Sorry, I can't answer just now. Please write again in a little while.";
                let answer = Answer::new(person.telegram(), newest.number(), excuse);
                self.answers.add(&answer).await?;

                Ok(Turn::Excused(answer, error))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::{Message, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Change, Request, Terms, TurnId};

    use super::*;
    use crate::requests::change_request::ChangeRequest;
    use crate::testing::{FakeAgent, FakeAnswers, FakeMessages, FakeRequests};

    #[tokio::test]
    async fn a_turn_answers_all_written_since_the_last_answer_and_keeps_the_answer_to_send() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let requests = FakeRequests::new();
        let agent = FakeAgent::new(vec![
            Ok("Which colour?".to_owned()),
            Err(AgentError::new("the model could not be reached")),
        ]);
        let take_turn = TakeTurn::new(&messages, &answers, &requests, &agent);

        let sofa = Message::new(john.telegram(), MessageNumber::new(1), "A sofa");
        let budget = Message::new(john.telegram(), MessageNumber::new(2), "Under 500 AED");
        messages.add(&sofa).await.unwrap();
        messages.add(&budget).await.unwrap();
        let first = take_turn.run(&john).await.unwrap();

        // the requests he has when the turn starts are given, and one he ended isn't
        let turn = TurnId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(1));
        let sofa_terms = Terms::new(r#"{"want":"sofa"}"#);
        let sofa_request = Request::new(turn.request(1), john.telegram(), sofa_terms, "");
        let bike_terms = Terms::new(r#"{"want":"bike"}"#);
        let bike_request = Request::new(turn.request(2), john.telegram(), bike_terms, "");
        requests.add(&sofa_request).await.unwrap();
        requests.add(&bike_request).await.unwrap();
        ChangeRequest::new(&requests)
            .run(john.telegram(), bike_request.id(), &Change::End)
            .await
            .unwrap();

        let colour = Message::new(john.telegram(), MessageNumber::new(4), "Grey");
        messages.add(&colour).await.unwrap();
        let second = take_turn.run(&john).await.unwrap();
        let third = take_turn.run(&john).await.unwrap();

        let unsent = answers.unsent(john.telegram()).await.unwrap();
        assert_eq!(
            [first, second, third],
            [
                Turn::Answered(Answer::new(
                    john.telegram(),
                    MessageNumber::new(2),
                    "Which colour?"
                )),
                Turn::Excused(
                    unsent[1].clone(),
                    AgentError::new("the model could not be reached")
                ),
                Turn::Idle,
            ]
        );
        assert_eq!(
            agent.given().await,
            [
                vec![
                    "John Doe wrote: A sofa",
                    "John Doe wrote: Under 500 AED",
                    "answering from message 1",
                ],
                vec![
                    r#"John Doe has {"want":"sofa"}"#,
                    "John Doe wrote: A sofa",
                    "John Doe wrote: Under 500 AED",
                    "shopper answered: Which colour?",
                    "John Doe wrote: Grey",
                    "answering from message 4",
                ],
            ]
        );
        assert_eq!(
            unsent,
            [
                Answer::new(john.telegram(), MessageNumber::new(2), "Which colour?"),
                Answer::new(
                    john.telegram(),
                    MessageNumber::new(4),
                    "Sorry, I can't answer just now. Please write again in a little while."
                ),
            ]
        );
    }
}
