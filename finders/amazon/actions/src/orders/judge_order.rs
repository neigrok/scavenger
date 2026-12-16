use amazon_domain::price::Aed;
use amazon_domain::search::Query;
use async_trait::async_trait;
use finder::broker::{Order, Wanted};
use finder::judge::{Judge, JudgeError};
use finder_domain::answer::Answer;

use crate::reader::OrderReader;

// an order is read into the searches that would find it on Amazon. What no reading could change is answered
// first, without the model
pub struct JudgeOrder<'a> {
    reader: &'a dyn OrderReader,
}

impl<'a> JudgeOrder<'a> {
    pub fn new(reader: &'a dyn OrderReader) -> Self {
        Self { reader }
    }
}

#[async_trait]
impl Judge<Query> for JudgeOrder<'_> {
    async fn judge(&self, order: &Order) -> Result<Answer<Query>, JudgeError> {
        match order.wanted() {
            Wanted::Items => {}
            Wanted::Market => {
                return Ok(Answer::No {
                    reason: "The order asks for a market, and the Amazon finder only finds things."
                        .to_owned(),
                });
            }
        }

        let budget =
            order.budget().map(|budget| Aed::parse(budget.amount(), budget.currency())).transpose();

        let budget = match budget {
            Ok(budget) => budget,
            Err(error) => {
                return Ok(Answer::No {
                    reason: format!("The order's budget can't be served: {error}."),
                });
            }
        };

        let reading = self.reader.read(order).await?;

        Ok(reading.answer(budget))
    }
}

#[cfg(test)]
mod tests {
    use finder::broker::Budget;

    use super::*;
    use crate::testing::{ScriptedReader, order};

    #[tokio::test]
    async fn a_market_or_a_budget_outside_aed_is_answered_no_unread() {
        let reader = ScriptedReader::lamps();
        let judge = JudgeOrder::new(&reader);

        let market = judge.judge(&order(1, None).with_wanted(Wanted::Market)).await.unwrap();
        let dollars = judge.judge(&order(2, Some(Budget::new("100.00", "USD")))).await.unwrap();

        assert_eq!(*reader.reads.lock().await, 0);
        assert_eq!(
            [market.reason(), dollars.reason()],
            [
                "The order asks for a market, and the Amazon finder only finds things.",
                "The order's budget can't be served: Amazon.ae prices in AED, not in USD."
            ]
        );
    }

    #[tokio::test]
    async fn an_order_is_read_into_searches_within_its_budget() {
        let reader = ScriptedReader::lamps();

        let answer = JudgeOrder::new(&reader)
            .judge(&order(1, Some(Budget::new("200.00", "AED"))))
            .await
            .unwrap();

        assert_eq!(
            answer.reason(),
            "Watching Amazon.ae for \"floor lamp\", up to 200 AED, until the order ends."
        );
    }
}
