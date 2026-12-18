use async_trait::async_trait;
use counterparty::taking::broker::{Order, Wanted};
use counterparty::taking::judge::{Judge, JudgeError};
use counterparty_domain::answer::Answer;
use dubizzle_domain::answer::Budget;
use dubizzle_domain::query::Query;

use crate::reader::OrderReader;

// an order is read into the searches that would find it: kept hot for two days from its publishing, or run once for a
// market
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
    fn brings(&self) -> &'static [Wanted] {
        &[Wanted::Items, Wanted::Market]
    }

    async fn judge(&self, order: &Order) -> Result<Answer<Query>, JudgeError> {
        match order.wanted() {
            Wanted::Items => {}
            // a market order names no budget: whatever it costs, a listing is in the market
            Wanted::Market => return Ok(self.reader.read(order).await?.market()),
            Wanted::Report | Wanted::Research | Wanted::Unknown => {
                unreachable!(
                    "the desk answers no, unread, an order for what the counterparty doesn't bring"
                )
            }
        }

        let budget = order
            .budget()
            .map(|budget| Budget::parse(budget.amount(), budget.currency()))
            .transpose();

        let budget = match budget {
            Ok(budget) => budget,
            // an order never changes: a budget that can't be read now never will be
            Err(error) => {
                return Ok(Answer::No {
                    reason: format!("The order can't be served: {error}."),
                });
            }
        };

        let reading = self.reader.read(order).await?;

        Ok(reading.answer(budget, order.published_at()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ScriptedReader, order};

    #[tokio::test]
    async fn an_unreadable_budget_is_answered_no_unread() {
        let reader = ScriptedReader::corollas();

        let answer = JudgeOrder::new(&reader).judge(&order(1, "forty thousand")).await.unwrap();

        assert_eq!(*reader.reads.lock().await, 0);
        assert_eq!(
            answer,
            Answer::No {
                reason: "The order can't be served: the budget amount `forty thousand` isn't a \
                         number."
                    .to_owned()
            }
        );
    }
}
