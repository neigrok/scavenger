use async_trait::async_trait;
use counterparty::taking::broker::{Order, Wanted};
use counterparty::taking::judge::{Judge, JudgeError};
use counterparty_domain::answer::Answer;
use telegram_domain::money::Price;
use telegram_domain::query::Asked;

use crate::reader::OrderReader;
use crate::repositories::ChatRepository;

// an order is read once, and answered yes only for what the watched chats could sell within its budget, or for the
// market of what they sell
pub struct JudgeOrder<'a> {
    reader: &'a dyn OrderReader,
    chats: &'a dyn ChatRepository,
}

impl<'a> JudgeOrder<'a> {
    pub fn new(reader: &'a dyn OrderReader, chats: &'a dyn ChatRepository) -> Self {
        Self { reader, chats }
    }
}

#[async_trait]
impl Judge<Asked> for JudgeOrder<'_> {
    fn brings(&self) -> &'static [Wanted] {
        &[Wanted::Items, Wanted::Market]
    }

    async fn judge(&self, order: &Order) -> Result<Answer<Asked>, JudgeError> {
        match order.wanted() {
            Wanted::Items => {}
            // a market order names no budget: whatever a post asks, it is in the market
            Wanted::Market => {
                let reading = self.reader.read(order).await?;
                let chats = self.chats.all().await?;

                return Ok(reading.market(&chats));
            }
            Wanted::Report | Wanted::Research | Wanted::Unknown => {
                unreachable!(
                    "the desk answers no, unread, an order for what the counterparty doesn't bring"
                )
            }
        }

        let budget = order
            .budget()
            .map(|budget| Price::parse(budget.amount(), budget.currency()))
            .transpose();

        let budget = match budget {
            Ok(budget) => budget,
            // an order never changes: a budget that can't be read now never will be
            Err(error) => {
                return Ok(Answer::No {
                    reason: format!("The order's budget can't be read: {error}."),
                });
            }
        };

        let reading = self.reader.read(order).await?;
        let chats = self.chats.all().await?;

        Ok(reading.answer(budget, &chats))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeChats, ScriptedOrderReader, order, watched_chat};

    #[tokio::test]
    async fn an_order_is_answered_for_the_chats_watched_within_its_budget() {
        let reader = ScriptedOrderReader::sofas();
        let chats = FakeChats::new();

        chats.put(&watched_chat()).await.unwrap();

        let answer = JudgeOrder::new(&reader, &chats)
            .judge(&order(1, Some(("500.00", "AED"))))
            .await
            .unwrap();

        assert_eq!(
            answer.reason(),
            "Watching @fleamarket for \"sofa\" in furniture, up to 500 AED."
        );
    }

    #[tokio::test]
    async fn a_market_order_is_answered_with_the_market_of_what_the_chats_sell() {
        let reader = ScriptedOrderReader::sofas();
        let chats = FakeChats::new();

        chats.put(&watched_chat()).await.unwrap();

        let market = order(1, None).with_wanted(Wanted::Market);
        let answer = JudgeOrder::new(&reader, &chats).judge(&market).await.unwrap();

        assert_eq!(
            answer.reason(),
            "Telling the market of \"sofa\" in furniture on @fleamarket."
        );
    }

    #[tokio::test]
    async fn an_unreadable_budget_is_answered_no_unread() {
        let reader = ScriptedOrderReader::sofas();
        let chats = FakeChats::new();

        let answer = JudgeOrder::new(&reader, &chats)
            .judge(&order(1, Some(("five hundred", "AED"))))
            .await
            .unwrap();

        assert_eq!(*reader.reads.lock().await, 0);
        assert_eq!(
            answer,
            Answer::No {
                reason: "The order's budget can't be read: \"five hundred\" is not an amount."
                    .to_owned()
            }
        );
    }
}
