use finder::broker::{Broker, BrokerError, Order, OrderId, Verdict};
use telegram_domain::answer::Answer;
use telegram_domain::money::Price;

use crate::reader::{OrderReader, ReaderError};
use crate::repositories::{AnswerRepository, ChatRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum AnswerOrderError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Reader(#[from] ReaderError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// an order is read once: its answer is kept before it is sent, and sent again as kept
pub struct AnswerOrder<'a> {
    broker: &'a dyn Broker,
    reader: &'a dyn OrderReader,
    answers: &'a dyn AnswerRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> AnswerOrder<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        reader: &'a dyn OrderReader,
        answers: &'a dyn AnswerRepository,
        chats: &'a dyn ChatRepository,
    ) -> Self {
        Self {
            broker,
            reader,
            answers,
            chats,
        }
    }

    pub async fn run(&self, order: &Order) -> Result<Answer, AnswerOrderError> {
        if let Some(kept) = self.answers.find(order.id()).await? {
            self.send(order.id(), &kept).await?;

            return Ok(kept);
        }

        let budget = order
            .budget()
            .map(|budget| Price::parse(budget.amount(), budget.currency()))
            .transpose();

        let answer = match budget {
            Ok(budget) => {
                let reading = self.reader.read(order).await?;
                let chats = self.chats.all().await?;

                Answer::new(reading, budget, &chats)
            }
            // an order never changes: a budget that can't be read now never will be
            Err(error) => Answer::No {
                reason: format!("The order's budget can't be read: {error}."),
            },
        };

        self.answers.keep(order.id(), &answer).await?;
        self.send(order.id(), &answer).await?;

        Ok(answer)
    }

    async fn send(&self, order: OrderId, answer: &Answer) -> Result<(), BrokerError> {
        let verdict = match answer {
            Answer::Yes { .. } => Verdict::Yes,
            Answer::No { .. } => Verdict::No,
        };

        match self.broker.answer(order, verdict, answer.reason()).await {
            Ok(()) => Ok(()),
            // the broker's answer stands, and a kept yes goes on matching
            Err(BrokerError::AnswerFinal { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use finder::testing::FakeBroker;

    use super::*;
    use crate::testing::{FakeAnswers, FakeChats, ScriptedOrderReader, order, watched_chat};

    #[tokio::test]
    async fn an_order_is_read_once_and_its_kept_answer_is_sent_again() {
        let broker = FakeBroker::new();
        let reader = ScriptedOrderReader::sofas();
        let answers = FakeAnswers::new();
        let chats = FakeChats::new();
        let sofa_order = order(1, Some(("500.00", "AED")));

        chats.put(&watched_chat()).await.unwrap();

        let action = AnswerOrder::new(&broker, &reader, &answers, &chats);

        let first = action.run(&sofa_order).await.unwrap();
        let second = action.run(&sofa_order).await.unwrap();

        let sent = broker
            .answers
            .lock()
            .await
            .iter()
            .map(|(_, verdict, reason)| (*verdict, reason.clone()))
            .collect::<Vec<_>>();
        let reason = "Watching @fleamarket for \"sofa\" in furniture, up to 500 AED.".to_owned();

        assert_eq!(first, second);
        assert_eq!(*reader.reads.lock().await, 1);
        assert_eq!(
            sent,
            [(Verdict::Yes, reason.clone()), (Verdict::Yes, reason)]
        );
    }

    #[tokio::test]
    async fn an_unreadable_budget_is_answered_no_unread() {
        let broker = FakeBroker::new();
        let reader = ScriptedOrderReader::sofas();
        let answers = FakeAnswers::new();
        let chats = FakeChats::new();

        AnswerOrder::new(&broker, &reader, &answers, &chats)
            .run(&order(1, Some(("five hundred", "AED"))))
            .await
            .unwrap();

        let sent = broker
            .answers
            .lock()
            .await
            .iter()
            .map(|(_, verdict, reason)| (*verdict, reason.clone()))
            .collect::<Vec<_>>();

        assert_eq!(*reader.reads.lock().await, 0);
        assert_eq!(
            sent,
            [(
                Verdict::No,
                "The order's budget can't be read: \"five hundred\" is not an amount.".to_owned()
            )]
        );
    }
}
