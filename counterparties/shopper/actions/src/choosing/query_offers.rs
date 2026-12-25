use shopper_domain::choosing::sheet::Sheet;
use shopper_domain::task::TaskId;

use crate::choosing::offer_queries::{OfferQueries, QueryError};
use crate::tasks::TaskTables;

// what a query finds among a task's offers, as they are now
pub struct QueryOffers<'a> {
    tables: TaskTables<'a>,
    queries: &'a dyn OfferQueries,
}

impl<'a> QueryOffers<'a> {
    pub fn new(tables: TaskTables<'a>, queries: &'a dyn OfferQueries) -> Self {
        Self { tables, queries }
    }

    pub async fn run(&self, task: TaskId, query: &str) -> Result<Sheet, QueryError> {
        let listings = self.tables.listings.by_task(task).await?;

        self.queries.ask(&Sheet::offers(&listings), query).await
    }
}
