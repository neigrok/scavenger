use shopper_domain::batch::{Batch, Write};
use shopper_domain::choosing::choice::PickError;
use shopper_domain::choosing::pick::Picked;
use shopper_domain::choosing::sheet::Sheet;
use shopper_domain::coverage::Coverage;
use shopper_domain::task::TaskId;
use shopper_domain::task_report::ReportBody;
use time::OffsetDateTime;

use crate::choosing::offer_queries::{OfferQueries, QueryError};
use crate::repositories::{Batches, StoreError};
use crate::tasks::TaskTables;
use crate::tasks::report::{ReportError, ReportTask};

#[derive(Debug, thiserror::Error)]
pub enum AdvisePickError {
    #[error("this task isn't chosen for by its agent")]
    NotChosen,
    #[error(transparent)]
    Pick(#[from] PickError),
    #[error("wakes_on: {0}")]
    Query(#[from] QueryError),
    #[error("wakes_on has to select the number of each offer it finds")]
    Nameless,
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// reports the offer its agent chose, and keeps what is worth waking it for while it watches
pub struct AdvisePick<'a> {
    tables: TaskTables<'a>,
    queries: &'a dyn OfferQueries,
    batches: &'a dyn Batches,
}

impl<'a> AdvisePick<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        queries: &'a dyn OfferQueries,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            queries,
            batches,
        }
    }

    pub async fn run(
        &self,
        task: TaskId,
        words: &str,
        offers: &[Picked],
        wakes_on: &str,
        now: OffsetDateTime,
    ) -> Result<(), AdvisePickError> {
        let pick = loop {
            let Some(choice) = self.tables.bought.choices.find(task).await? else {
                return Err(AdvisePickError::NotChosen);
            };
            let listings = self.tables.listings.by_task(task).await?;
            let searches = self.tables.searches.by_task(task).await?;

            let unfinished = Coverage::new(&searches, &listings).unfinished();
            let pick = choice.pick(words, offers.to_vec(), &listings, unfinished)?;

            let found = self.queries.ask(&Sheet::offers(&listings), wakes_on).await?;
            let Some(found) = found.numbers() else {
                return Err(AdvisePickError::Nameless);
            };
            let mut batch = Batch::new();
            batch.write(Write::ChangedChoice(choice.waking_on(wakes_on, found)));

            match self.batches.commit(&batch).await {
                Ok(()) => break pick,
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("keep a choice", &error.to_string()).into());
                }
            }
        };

        ReportTask::new(self.tables, self.batches).run(task, ReportBody::Pick(pick), now).await?;
        Ok(())
    }
}
