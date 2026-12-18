use counterparty_domain::answer::Answer;

use crate::taking::answers::{Answers, AnswersError};
use crate::taking::broker::{Broker, BrokerError, Order, OrderId, Verdict};
use crate::taking::judge::{Judge, JudgeError};

// the broker takes a reason of this many bytes at most, and an answer is kept before it is sent: one too long
// would be refused for as long as its order is active
const REASON_BYTES: usize = 2000;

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

        let wanted = order.wanted();
        let brings = self.judge.brings();
        let answer = match brings.contains(&wanted) {
            true => self.judge.judge(order).await?.with_reason_within(REASON_BYTES),
            false => Answer::No {
                reason: format!(
                    "The order wants {}, and this counterparty brings {}.",
                    wanted.name(),
                    brings.iter().map(|kind| kind.name()).collect::<Vec<_>>().join(" or ")
                ),
            },
        };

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
    use crate::taking::broker::Wanted;
    use crate::taking::testing::{FakeAnswers, FakeBroker, FakeJudge, order};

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
    async fn an_order_for_what_the_counterparty_never_brings_is_answered_no_unread() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let report = order(1, "a sofa").with_wanted(Wanted::Report);

        let answered = AnswerOrder::new(&broker, &judge, &answers).run(&report).await.unwrap();

        assert!(judge.judged.lock().await.is_empty());
        assert_eq!(
            answered.reason(),
            "The order wants a report, and this counterparty brings things on offer."
        );
        assert_eq!(broker.answers.lock().await[0].1, Verdict::No);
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

    #[tokio::test]
    async fn a_reason_longer_than_the_broker_takes_is_kept_and_sent_cut() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        // the 2000th byte falls inside a letter
        let long = order(1, &format!("my {}", "диван".repeat(400)));

        let answered = AnswerOrder::new(&broker, &judge, &answers).run(&long).await.unwrap();

        let sent = broker.answers.lock().await[0].2.clone();
        assert_eq!(sent.len(), 1999);
        assert_eq!(answered.reason(), sent);
        assert_eq!(answers.kept.lock().await[&long.id()].reason(), sent);
    }
}
