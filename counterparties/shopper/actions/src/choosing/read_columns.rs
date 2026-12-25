use shopper_domain::choosing::sheet::Sheet;
use shopper_domain::coverage::Coverage;
use shopper_domain::task::TaskId;

use crate::repositories::StoreError;
use crate::tasks::TaskTables;

// what the table of a task's offers holds, by the names a query is written in, and who has looked so far
pub struct ReadColumns<'a> {
    tables: TaskTables<'a>,
}

impl<'a> ReadColumns<'a> {
    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn run(&self, task: TaskId) -> Result<String, StoreError> {
        let listings = self.tables.listings.by_task(task).await?;
        let searches = self.tables.searches.by_task(task).await?;
        let coverage = Coverage::new(&searches, &listings).words();
        if listings.is_empty() {
            return Ok(format!("No offers are found yet. Asked: {coverage}."));
        }

        Ok(format!(
            "{} offers. By source: {coverage}.\nEach column of offers, how many fill it, and with what; a yes is 1 and \
             a no is 0.\n{}",
            listings.len(),
            Sheet::offers(&listings).columns_in_words()
        ))
    }
}
