use shopper_domain::buying::vocabulary::{Said, Vocabulary};
use shopper_domain::task::TaskId;

use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::StoreError;
use crate::tasks::TaskTables;

// what is said of a purchase's offers, by the names criteria are written in, with who has looked so far
pub struct ReadVariables<'a> {
    tables: TaskTables<'a>,
}

impl<'a> ReadVariables<'a> {
    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn run(&self, task: TaskId) -> Result<String, StoreError> {
        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let offers = reading.dossiers().len();
        let coverage = reading.coverage().words();
        if offers == 0 {
            return Ok(format!("No offers are found yet. Asked: {coverage}."));
        }

        let vocabulary = Vocabulary::new(reading.dossiers());
        let said = vocabulary.said().iter().map(Said::words).collect::<Vec<_>>().join("\n");

        Ok(format!(
            "{offers} offers. By source: {coverage}.\nEach variable, how many of them say it, and what they say. A \
             yes is said only where an ad names the thing: unsaid is not a no.\n{said}"
        ))
    }
}
