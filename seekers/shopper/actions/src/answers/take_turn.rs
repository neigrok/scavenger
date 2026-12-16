use shopper_domain::answer::Answer;
use shopper_domain::card::Card;
use shopper_domain::people::Person;
use shopper_domain::request::Request;
use shopper_domain::transcript::Transcript;

use crate::agent::{Agent, AgentError, Briefing};
use crate::repositories::{
    AnswerRepository, CardRepository, JudgmentRepository, MessageRepository, RequestRepository,
    StoreError,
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
    requests: &'a dyn RequestRepository,
    judgments: &'a dyn JudgmentRepository,
    cards: &'a dyn CardRepository,
    agent: &'a dyn Agent,
}

impl<'a> TakeTurn<'a> {
    pub fn new(
        messages: &'a dyn MessageRepository,
        answers: &'a dyn AnswerRepository,
        requests: &'a dyn RequestRepository,
        judgments: &'a dyn JudgmentRepository,
        cards: &'a dyn CardRepository,
        agent: &'a dyn Agent,
    ) -> Self {
        Self {
            messages,
            answers,
            requests,
            judgments,
            cards,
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

        // the newest cards, and any older one a message replies to
        let mut cards = self.cards.recent(person.telegram(), Card::SHOWN).await?;
        for replied in transcript.replied_to() {
            if cards.iter().all(|card| card.number() != replied)
                && let Some(card) = self.cards.find(person.telegram(), replied).await?
            {
                cards.insert(0, card);
            }
        }

        let judged = requests
            .iter()
            .map(Request::id)
            .chain(cards.iter().map(Card::request))
            .collect::<Vec<_>>();
        let judgments = self.judgments.on_requests(&judged).await?;

        let briefing = Briefing::new(
            person,
            transcript.lines(),
            first.number(),
            &requests,
            &judgments,
            &cards,
        );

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
    use shopper_domain::card::CardFace;
    use shopper_domain::judgment::{Judgment, Mark, Opinion, Ruling};
    use shopper_domain::message::{Message, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Change, Request, Terms, TurnId};
    use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::requests::change_request::ChangeRequest;
    use crate::testing::{
        FakeAgent, FakeAnswers, FakeCards, FakeJudgments, FakeMessages, FakeRequests,
    };

    #[tokio::test]
    async fn a_turn_answers_all_written_since_the_last_answer_and_keeps_the_answer_to_send() {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cards = FakeCards::new();
        let agent = FakeAgent::new(vec![
            Ok("Which colour?".to_owned()),
            Err(AgentError::new("the model could not be reached")),
        ]);
        let take_turn = TakeTurn::new(&messages, &answers, &requests, &judgments, &cards, &agent);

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

    #[tokio::test]
    async fn a_turn_is_given_the_newest_cards_and_the_older_one_a_message_replies_to_with_what_was_pressed()
     {
        let john = Person::new("John Doe", TelegramId::new(100));
        let messages = FakeMessages::new();
        let answers = FakeAnswers::new();
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cards = FakeCards::new();
        let agent = FakeAgent::new(vec![Ok("Noted".to_owned())]);
        let turn = TurnId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(1));
        let request = turn.request(1);

        // more cards than a turn reads, the first of them disliked
        for number in 1..=22_i64 {
            let title = format!("Sofa {number}");
            let place = FindingPlace::new(Uuid::from_u128(1), number as u64);
            let item = ItemId::unreferenced(place);
            let face = CardFace::new(&title, "Grey, as you asked", None, None);
            let card = Card::new(
                john.telegram(),
                MessageNumber::new(number),
                request,
                item,
                face,
            );
            cards.add(&card).await.unwrap();

            let seen_at = datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(number);
            let sighting = Sighting::new(
                item,
                place,
                seen_at,
                &title,
                None,
                TextDigest::new("a sofa"),
            );
            let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
            let judged = Judgment::new(request, sighting).judged(fits, 1);
            let kept = if number == 1 {
                judged.marked(Mark::Disliked)
            } else {
                judged
            };
            judgments.add(&kept).await.unwrap();
        }
        let why = Message::new(john.telegram(), MessageNumber::new(30), "Too wide")
            .with_replying_to(Some(MessageNumber::new(1)));
        messages.add(&why).await.unwrap();

        TakeTurn::new(&messages, &answers, &requests, &judgments, &cards, &agent)
            .run(&john)
            .await
            .unwrap();
        let given = agent.given().await.remove(0);

        assert_eq!(given.len(), 23);
        assert_eq!(
            [&given[0], &given[1], &given[20], &given[21]],
            [
                "John Doe was shown Sofa 1, marked Some(Disliked)",
                "John Doe was shown Sofa 3, marked None",
                "John Doe was shown Sofa 22, marked None",
                "John Doe wrote: Too wide",
            ]
        );
    }
}
