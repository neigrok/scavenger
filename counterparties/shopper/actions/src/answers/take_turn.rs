use shopper_domain::answer::Answer;
use shopper_domain::message::Message;
use shopper_domain::people::Person;
use shopper_domain::showing::Showing;
use shopper_domain::transcript::Transcript;

use crate::agent::{Agent, AgentError, Briefing, Shown};
use crate::repositories::{
    AnswerRepository, ErrandRepository, LiveMessageRepository, MessageRepository,
    ShowingRepository, StoreError,
};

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
    errands: &'a dyn ErrandRepository,
    showings: &'a dyn ShowingRepository,
    live_messages: &'a dyn LiveMessageRepository,
    agent: &'a dyn Agent,
}

impl<'a> TakeTurn<'a> {
    // how many of the newest messages that showed something a turn is given: a whole answer, which is a message of
    // its own and one for each of its picks, and a little more
    const SHOWN: usize = 8;

    pub fn new(
        messages: &'a dyn MessageRepository,
        answers: &'a dyn AnswerRepository,
        errands: &'a dyn ErrandRepository,
        showings: &'a dyn ShowingRepository,
        live_messages: &'a dyn LiveMessageRepository,
        agent: &'a dyn Agent,
    ) -> Self {
        Self {
            messages,
            answers,
            errands,
            showings,
            live_messages,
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

        let open = self.errands.open(person.telegram()).await?;
        let shown = self.shown(person, &waiting).await?;
        let briefing = Briefing::new(person, transcript.lines(), first.id(), &open, &shown);

        match self.agent.take_turn(&briefing).await {
            Ok(said) => {
                let answer = Answer::new(newest.id(), said.words()).with_reaction(said.reaction());
                self.answers.add(&answer).await?;

                Ok(Turn::Answered(answer))
            }
            Err(error) => {
                let excuse =
                    "Sorry, I can't answer just now. Please write again in a little while.";
                let answer = Answer::new(newest.id(), excuse);
                self.answers.add(&answer).await?;

                Ok(Turn::Excused(answer, error))
            }
        }
    }

    // whatever older they reply to now, in the order replied, then what they were shown lately, oldest first
    async fn shown(&self, person: &Person, waiting: &[&Message]) -> Result<Vec<Shown>, StoreError> {
        let recent = self.showings.recent(person.telegram(), Self::SHOWN).await?;

        let mut showings: Vec<Showing> = Vec::new();
        for replied in waiting.iter().filter_map(|message| message.replying_to()) {
            if recent.iter().chain(&showings).any(|showing| showing.message() == replied) {
                continue;
            }
            if let Some(showing) = self.showings.find(replied).await? {
                showings.push(showing);
                continue;
            }
            if let Some(live) = self.live_messages.find(replied).await? {
                showings.push(Showing::new(live.message(), live.errand(), Vec::new()));
            }
        }
        showings.extend(recent);

        let mut shown = Vec::new();
        for showing in showings {
            if let Some(errand) = self.errands.find(showing.errand()).await? {
                let candidates = showing.candidates().to_vec();
                shown.push(Shown::new(showing.message(), errand, candidates));
            }
        }

        Ok(shown)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::candidate::CandidateNumber;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::showing::LiveMessage;

    use super::*;
    use crate::agent::Said;
    use crate::errands::stop_errand::StopErrand;
    use crate::repositories::Batches;
    use crate::testing::{FakeAgent, FakeAnswers, FakeErrands, FakeMessages, errand};

    #[tokio::test]
    async fn a_turn_answers_all_written_since_the_last_answer_and_is_given_only_the_errands_open_now()
     {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let errands = FakeErrands::new();
        let agent = FakeAgent::new(vec![
            Ok(Said::new("Which colour?")),
            Err(AgentError::new("the model could not be reached")),
        ]);
        let take_turn = TakeTurn::new(&messages, &answers, &errands, &errands, &errands, &agent);

        let message = |number| {
            MessageId::new(
                TelegramId::new(1),
                john.telegram(),
                MessageNumber::new(number),
            )
        };
        let sofa = Message::new(message(1), "A sofa");
        let budget = Message::new(message(2), "Under 500 AED");
        messages.add(&sofa).await.unwrap();
        messages.add(&budget).await.unwrap();
        let first = take_turn.run(&john).await.unwrap();

        let sofa_errand = errand(100, 1, &["sofa"]);
        let bike_errand = errand(100, 2, &["bike"]);
        for errand in [&sofa_errand, &bike_errand] {
            let mut batch = Batch::new();
            batch.write(Write::NewErrand(errand.clone()));
            errands.commit(&batch).await.unwrap();
        }
        StopErrand::new(&errands, &errands)
            .run(john.telegram(), bike_errand.id(), bike_errand.started_at())
            .await
            .unwrap();

        let colour = Message::new(message(4), "Grey");
        messages.add(&colour).await.unwrap();
        let second = take_turn.run(&john).await.unwrap();
        let third = take_turn.run(&john).await.unwrap();

        let unsent = answers.unsent(john.telegram()).await.unwrap();
        let said = unsent.iter().map(Answer::text).collect::<Vec<_>>();
        assert_eq!(
            said,
            [
                "Which colour?",
                "Sorry, I can't answer just now. Please write again in a little while.",
            ]
        );
        assert_eq!(
            [first, second, third],
            [
                Turn::Answered(unsent[0].clone()),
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
                    "John Doe has sofa open",
                    "John Doe wrote: A sofa",
                    "John Doe wrote: Under 500 AED",
                    "shopper answered: Which colour?",
                    "John Doe wrote: Grey",
                    "answering from message 4",
                ],
            ]
        );
    }

    #[tokio::test]
    async fn a_turn_is_given_what_was_shown_lately_and_the_older_message_replied_to() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let errands = FakeErrands::new();
        let agent = FakeAgent::new(vec![Ok(Said::new("Noted"))]);

        let message = |number| {
            MessageId::new(
                TelegramId::new(1),
                john.telegram(),
                MessageNumber::new(number),
            )
        };

        // ten messages with picks, and before them all the live message of the first errand
        for number in 1..=10_u32 {
            let errand = errand(100, number, &[&format!("sofa {number}")]);
            let shown = vec![CandidateNumber::new(1)];
            let showing = Showing::new(message(10 + i64::from(number)), errand.id(), shown);

            let mut batch = Batch::new();
            batch.write(Write::NewErrand(errand.clone()));
            batch.write(Write::Showing(showing));
            errands.commit(&batch).await.unwrap();

            if number == 1 {
                let live = LiveMessage::new(errand.id(), message(9));
                crate::repositories::LiveMessageRepository::put(&errands, &live).await.unwrap();
            }
        }
        for (number, replying_to) in [(30, 9), (31, 12), (32, 14)] {
            let why = Message::new(message(number), "Too wide")
                .with_replying_to(Some(message(replying_to)));
            messages.add(&why).await.unwrap();
        }

        TakeTurn::new(&messages, &answers, &errands, &errands, &errands, &agent)
            .run(&john)
            .await
            .unwrap();
        let given = agent.given().await.remove(0);
        let shown = given.iter().filter(|line| line.contains("showed")).collect::<Vec<_>>();

        assert_eq!(
            shown,
            [
                "9 showed 0 of sofa 1",
                "12 showed 1 of sofa 2",
                "13 showed 1 of sofa 3",
                "14 showed 1 of sofa 4",
                "15 showed 1 of sofa 5",
                "16 showed 1 of sofa 6",
                "17 showed 1 of sofa 7",
                "18 showed 1 of sofa 8",
                "19 showed 1 of sofa 9",
                "20 showed 1 of sofa 10",
            ]
        );
    }
}
