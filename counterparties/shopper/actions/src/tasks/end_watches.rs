use shopper_domain::batch::{Batch, Write};
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, StoreError};
use crate::tasks::TaskTables;

pub struct EndWatches<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> EndWatches<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches) -> Self {
        Self { tables, batches }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<usize, StoreError> {
        let ended = self.tables.tasks.ended_watch(now).await?;
        let mut closed = 0;
        for task in ended {
            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(task.unwatched()));
            match self.batches.commit(&batch).await {
                Ok(()) => closed += 1,
                Err(CommitError::OutdatedTask(_)) => {}
                Err(e) => return Err(StoreError::new("end a watch", &e.to_string())),
            }
        }
        Ok(closed)
    }
}
