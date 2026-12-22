use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::people::Person;
use shopper_domain::session::SessionId;
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};
use crate::tasks::TaskTables;

// wakes a watching task once what its looks brought has gathered for a while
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
                .map(|listing| listing.number().value())
                .filter(|number| *number > task.watch_from())
                .collect::<Vec<_>>();
            let newest = new.iter().copied().max().unwrap_or(task.watch_from());
            let looked = task.clone().looked(newest);

            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(looked));
            if !new.is_empty() {
                let person = self.people.find(task.person()).await?;
                let owner = person.as_ref().map_or("the shopper", Person::name);
                let numbers =
                    new.iter().map(|number| format!("#{number}")).collect::<Vec<_>>().join(", ");
                let told = format!(
                    "(Not from {owner}: new while watching: {numbers}. Read them with read_listings beside your \
                     picks: report picks again only if something beats one of them, or report the new ones that \
                     would do if you have no picks yet.)"
                );
                let session = SessionId::task(task.id().uuid());
                batch.write(Write::Notice(NewNotice::progress(session, &told, now)));
            }

            match self.batches.commit(&batch).await {
                Ok(()) => woken += 1,
                Err(CommitError::OutdatedTask(_)) => {}
                Err(e) => return Err(StoreError::new("wake a watch", &e.to_string())),
            }
        }
        Ok(woken)
    }
}
