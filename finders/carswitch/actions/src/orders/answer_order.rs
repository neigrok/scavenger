use carswitch_domain::answer::{Answer, Budget};
use carswitch_domain::catalogue::Catalogue;
use finder::broker::{Broker, BrokerError, Order, OrderId, Verdict};

use crate::answers::{Answers, AnswersError};
use crate::reader::{OrderReader, ReaderError};

#[derive(Debug, thiserror::Error)]
pub enum AnswerOrderError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Reader(#[from] ReaderError),
    #[error(transparent)]
    Answers(#[from] AnswersError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    answer: Answer,
    fresh: bool,
}

impl Answered {
    pub fn new(answer: Answer, fresh: bool) -> Self {
        Self { answer, fresh }
    }

    pub fn answer(&self) -> &Answer {
        &self.answer
    }

    pub fn is_fresh(&self) -> bool {
        self.fresh
    }
}

pub struct AnswerOrder<'a> {
    broker: &'a dyn Broker,
    reader: &'a dyn OrderReader,
    answers: &'a dyn Answers,
}

impl<'a> AnswerOrder<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        reader: &'a dyn OrderReader,
        answers: &'a dyn Answers,
    ) -> Self {
        Self {
            broker,
            reader,
            answers,
        }
    }

    pub async fn run(
        &self,
        order: &Order,
        catalogue: &Catalogue,
    ) -> Result<Answered, AnswerOrderError> {
        if let Some(kept) = self.answers.kept(order.id()).await? {
            self.send(order.id(), &kept).await?;

            return Ok(Answered::new(kept, false));
        }

        let budget = order
            .budget()
            .map(|budget| Budget::parse(budget.amount(), budget.currency()))
            .transpose();

        let answer = match budget {
            Ok(budget) => {
                let reading = self.reader.read(order, catalogue).await?;

                Answer::new(reading, budget, catalogue)
            }
            // an order never changes: a budget that can't be read now never will be
            Err(error) => Answer::No {
                reason: format!("The order can't be served: {error}."),
            },
        };

        self.answers.keep(order.id(), &answer).await?;
        self.send(order.id(), &answer).await?;

        Ok(Answered::new(answer, true))
    }

    async fn send(&self, order: OrderId, answer: &Answer) -> Result<(), AnswerOrderError> {
        let verdict = match answer {
            Answer::Yes { .. } => Verdict::Yes,
            Answer::No { .. } => Verdict::No,
        };

        match self.broker.answer(order, verdict, answer.reason()).await {
            Ok(()) => Ok(()),
            // an answer is final: the broker's stands, and a yes keeps matching on the kept query
            Err(BrokerError::AnswerFinal { .. }) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use finder::testing::FakeBroker;

    use super::*;
    use crate::testing::{CountingReader, FakeAnswers, catalogue, order};

    #[tokio::test]
    async fn an_answer_is_kept_and_sent_as_a_verdict_with_its_reason() {
        let order = order(1, "55000.00");
        let broker = FakeBroker::new();
        let reader = CountingReader::new();
        let answers = FakeAnswers::new();

        let answered =
            AnswerOrder::new(&broker, &reader, &answers).run(&order, &catalogue()).await.unwrap();

        let reason = answered.answer().reason().to_owned();

        assert!(answered.is_fresh());
        assert!(reason.starts_with("Watching CarSwitch for a Toyota Camry"));
        assert_eq!(
            answers.kept.lock().unwrap().get(&order.id()),
            Some(answered.answer())
        );
        assert_eq!(
            *broker.answers.lock().await,
            [(order.id(), Verdict::Yes, reason)]
        );
    }

    #[tokio::test]
    async fn a_kept_answer_is_sent_again_and_never_read_again() {
        let order = order(1, "55000.00");
        let broker = FakeBroker::new();
        let reader = CountingReader::new();
        let answers = FakeAnswers::new();
        let action = AnswerOrder::new(&broker, &reader, &answers);

        let first = action.run(&order, &catalogue()).await.unwrap();
        let second = action.run(&order, &catalogue()).await.unwrap();

        assert!(!second.is_fresh());
        assert_eq!(first.answer(), second.answer());
        assert_eq!(*reader.reads.lock().unwrap(), 1);
        assert_eq!(broker.answers.lock().await.len(), 2);
    }

    #[tokio::test]
    async fn the_brokers_answer_stands_over_a_lost_one() {
        let order = order(1, "55000.00");
        let broker = FakeBroker::new();
        let reader = CountingReader::new();
        let answers = FakeAnswers::new();

        broker.answers.lock().await.push((order.id(), Verdict::No, "Sold out".to_owned()));

        let answered =
            AnswerOrder::new(&broker, &reader, &answers).run(&order, &catalogue()).await.unwrap();

        assert!(answered.answer().query().is_some());
        assert_eq!(broker.answers.lock().await.len(), 1);
    }

    #[tokio::test]
    async fn an_unreadable_budget_is_answered_no_unread() {
        let order = order(1, "fifty thousand");
        let broker = FakeBroker::new();
        let reader = CountingReader::new();
        let answers = FakeAnswers::new();

        AnswerOrder::new(&broker, &reader, &answers).run(&order, &catalogue()).await.unwrap();

        assert_eq!(*reader.reads.lock().unwrap(), 0);
        assert_eq!(
            *broker.answers.lock().await,
            [(
                order.id(),
                Verdict::No,
                "The order can't be served: the budget amount `fifty thousand` isn't a number."
                    .to_owned()
            )]
        );
    }
}
