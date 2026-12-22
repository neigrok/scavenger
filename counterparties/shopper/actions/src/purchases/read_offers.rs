use shopper_domain::buying::offer_table::{OfferQuery, OfferTable};
use shopper_domain::buying::value::Value;
use shopper_domain::task::TaskId;

use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::StoreError;
use crate::tasks::TaskTables;

// the offers a question asks for, a row each
pub struct ReadOffers<'a> {
    tables: TaskTables<'a>,
}

impl<'a> ReadOffers<'a> {
    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn run(&self, task: TaskId, query: &OfferQuery) -> Result<String, StoreError> {
        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let table = OfferTable::new(reading.dossiers(), query);
        if table.rows().is_empty() {
            return Ok(format!(
                "None of the {} offers from {} on: {} say all that is asked.",
                reading.dossiers().len(),
                query.skip() + 1,
                table.found()
            ));
        }

        let columns = query.columns().iter().map(ToString::to_string).collect::<Vec<_>>();
        let rows = table.rows().iter().map(|row| {
            let values = row
                .values()
                .iter()
                .map(|value| value.as_ref().map_or("?".to_owned(), Value::to_string));
            let cells = std::iter::once(reading.title(row.listing())).chain(values);

            cells.collect::<Vec<_>>().join(" | ")
        });

        Ok(format!(
            "{} to {} of the {} offers that say so, of {} in all:\noffer | {}\n{}",
            query.skip() + 1,
            query.skip() + table.rows().len(),
            table.found(),
            reading.dossiers().len(),
            columns.join(" | "),
            rows.collect::<Vec<_>>().join("\n")
        ))
    }
}
