use shopper_domain::buying::advice::{Advice, AdviceDraft, AdviceError};
use shopper_domain::task::TaskId;
use shopper_domain::task_report::{ReportBody, TaskReport};
use time::OffsetDateTime;

use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, StoreError};
use crate::tasks::TaskTables;
use crate::tasks::report::{ReportError, ReportTask};

#[derive(Debug, thiserror::Error)]
pub enum AdviseError {
    #[error("{0}")]
    Advice(#[from] AdviceError),
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// reports what a purchase comes to: the offer its ranking leads with, in the agent's words and the shopper's figures
pub struct Advise<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> Advise<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches) -> Self {
        Self { tables, batches }
    }

    pub async fn run(
        &self,
        task: TaskId,
        draft: &AdviceDraft,
        is_due: bool,
        now: OffsetDateTime,
    ) -> Result<TaskReport, AdviseError> {
        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let advice = Advice::new(
            draft,
            reading.purchase(),
            reading.dossiers(),
            reading.coverage(),
            is_due,
        )?;

        let report = ReportTask::new(self.tables, self.batches)
            .run(task, ReportBody::Advice(Box::new(advice)), now)
            .await?;

        Ok(report)
    }
}
