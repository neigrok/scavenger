use finder_domain::answer::Answer;

use crate::answers::{Answers, AnswersError};
use crate::broker::{Broker, BrokerError, Order, OrderId, Verdict};
use crate::judge::{Judge, JudgeError};

#[derive(Debug, thiserror::Error)]
pub enum AnswerOrderError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Judge(#[from] JudgeError),
    #[error(transparent)]
    Answers(#[from] AnswersError),
}

// an order is judged once: its answer is kept before it is sent, and sent again as kept
pub struct AnswerOrder<'a, Q> {
    broker: &'a dyn Broker,
    judge: &'a dyn Judge<Q>,
    answers: &'a dyn Answers<Q>,
}

impl<'a, Q: Send + Sync> AnswerOrder<'a, Q> {
    pub fn new(
        broker: &'a dyn Broker,
        judge: &'a dyn Judge<Q>,
        answers: &'a dyn Answers<Q>,
    ) -> Self {
        Self {
            broker,
            judge,
            answers,
        }
    }

    pub async fn run(&self, order: &Order) -> Result<Answer<Q>, AnswerOrderError> {
        if let Some(kept) = self.answers.kept(order.id()).await? {
            self.send(order.id(), &kept).await?;

            return Ok(kept);
        }

        let answer = self.judge.judge(order).await?;

        self.answers.keep(order.id(), &answer).await?;
        self.send(order.id(), &answer).await?;

        Ok(answer)
    }

    async fn send(&self, order: OrderId, answer: &Answer<Q>) -> Result<(), BrokerError> {
        let verdict = match answer {
            Answer::Yes { .. } => Verdict::Yes,
            Answer::No { .. } => Verdict::No,
        };

        match self.broker.answer(order, verdict, answer.reason()).await {
            Ok(()) => Ok(()),
            // the broker's answer stands, and a kept yes goes on looking
            Err(BrokerError::AnswerFinal { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeAnswers, FakeBroker, FakeJudge, order};

    #[tokio::test]
    async fn an_order_is_judged_once_and_its_kept_answer_is_sent_again() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let sofa = order(1, "a sofa");

        let action = AnswerOrder::new(&broker, &judge, &answers);

        let first = action.run(&sofa).await.unwrap();
        let second = action.run(&sofa).await.unwrap();

        let yes = Answer::Yes {
            query: "a sofa".to_owned(),
            reason: "Looking for a sofa.".to_owned(),
        };
        let sent = (sofa.id(), Verdict::Yes, "Looking for a sofa.".to_owned());

        assert_eq!([first, second], [yes.clone(), yes.clone()]);
        assert_eq!(*judge.judged.lock().await, [sofa.id()]);
        assert_eq!(answers.kept.lock().await.get(&sofa.id()), Some(&yes));
        assert_eq!(*broker.answers.lock().await, [sent.clone(), sent]);
    }

    #[tokio::test]
    async fn the_brokers_answer_stands_over_one_whose_reply_was_lost() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let sofa = order(1, "a sofa");

        broker.answers.lock().await.push((sofa.id(), Verdict::No, "Sold out.".to_owned()));

        let answered = AnswerOrder::new(&broker, &judge, &answers).run(&sofa).await.unwrap();

        assert_eq!(answered.query(), Some(&"a sofa".to_owned()));
        assert_eq!(
            *broker.answers.lock().await,
            [(sofa.id(), Verdict::No, "Sold out.".to_owned())]
        );
    }
}
