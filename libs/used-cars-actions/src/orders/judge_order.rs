use async_trait::async_trait;
use counterparty::taking::broker::{Order, Wanted};
use counterparty::taking::judge::{Judge, JudgeError};
use counterparty_domain::answer::Answer;
use used_cars_domain::answer::Budget;
use used_cars_domain::catalogue::Catalogue;
use used_cars_domain::query::CarQuery;

use crate::reader::OrderReader;

// an order is read against the catalogue, and its budget caps what it is answered yes with
pub struct JudgeOrder<'a> {
    reader: &'a dyn OrderReader,
    catalogue: &'a Catalogue,
}

impl<'a> JudgeOrder<'a> {
    pub fn new(reader: &'a dyn OrderReader, catalogue: &'a Catalogue) -> Self {
        Self { reader, catalogue }
    }
}

#[async_trait]
impl Judge<CarQuery> for JudgeOrder<'_> {
    fn brings(&self) -> &'static [Wanted] {
        &[Wanted::Items]
    }

    async fn judge(&self, order: &Order) -> Result<Answer<CarQuery>, JudgeError> {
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

        let reading = self.reader.read(order, self.catalogue).await?;

        Ok(reading.answer(budget, self.catalogue))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CountingReader, camry, catalogue, order};

    #[tokio::test]
    async fn an_order_is_read_against_the_catalogue_and_capped_by_its_budget() {
        let reader = CountingReader::default();
        let catalogue = catalogue();

        let answer =
            JudgeOrder::new(&reader, &catalogue).judge(&order(1, "40000.00")).await.unwrap();

        assert_eq!(
            answer,
            Answer::Yes {
                query: camry(40000),
                reason: "Watching CarSwitch for a Toyota Camry, up to 40,000 AED, in Dubai. \
                         CarSwitch doesn't show ceramic coating: that's yours to judge."
                    .to_owned(),
            }
        );
    }

    #[tokio::test]
    async fn an_unreadable_budget_is_answered_no_unread() {
        let reader = CountingReader::default();
        let catalogue = catalogue();

        let answer =
            JudgeOrder::new(&reader, &catalogue).judge(&order(1, "fifty thousand")).await.unwrap();

        assert_eq!(*reader.reads.lock().unwrap(), 0);
        assert_eq!(
            answer,
            Answer::No {
                reason: "The order can't be served: the budget amount `fifty thousand` isn't a \
                         number."
                    .to_owned()
            }
        );
    }
}
