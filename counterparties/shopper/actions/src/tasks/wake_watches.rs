use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::session::SessionId;
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};
use crate::tasks::TaskTables;

pub struct WakeWatches<'a> {
    tables: TaskTables<'a>,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
}

impl<'a> WakeWatches<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            people,
            batches,
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<usize, StoreError> {
        let waking = self.tables.tasks.waking_watch(now).await?;
        let mut woken = 0;
        for task in waking {
            let listings = self.tables.listings.by_task(task.id()).await?;
            let new = listings
                .iter()
                .filter(|l| l.number().value() > task.watch_from())
                .map(|l| format!("#{} \"{}\"", l.number().value(), l.title()))
                .collect::<Vec<_>>();
            let owner = self
                .people
                .find(task.person())
                .await?
                .map(|p| p.name().to_owned())
                .unwrap_or_else(|| "the shopper".to_owned());
            let text = if new.is_empty() {
                format!("(Not from {owner}: a look while watching found nothing new.)")
            } else {
                format!(
                    "(Not from {owner}: new while watching: {}. Read them beside your picks: report picks again only if something beats one of them, or report the new ones that would do if you have no picks yet.)",
                    new.join(", ")
                )
            };
            let notice = NewNotice::new(SessionId::task(task.id().uuid()), &text, true, now);
            let cleared = task.with_watch_wake(None);
            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(cleared));
            batch.write(Write::Notice(notice));
            match self.batches.commit(&batch).await {
                Ok(()) => woken += 1,
                Err(CommitError::OutdatedTask(_)) => {}
                Err(e) => return Err(StoreError::new("wake a watch", &e.to_string())),
            }
        }
        Ok(woken)
    }
}
