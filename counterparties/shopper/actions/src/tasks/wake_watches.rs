use shopper_domain::batch::{Batch, Write};
use shopper_domain::choosing::choice::Choice;
use shopper_domain::choosing::sheet::Sheet;
use shopper_domain::listing::Listing;
use shopper_domain::notice::NewNotice;
use shopper_domain::people::Person;
use shopper_domain::session::SessionId;
use time::OffsetDateTime;
use tracing::warn;

use crate::choosing::offer_queries::{OfferQueries, QueryError};
use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};
use crate::tasks::TaskTables;

// wakes a watching task once what its looks brought has gathered for a while
pub struct WakeWatches<'a> {
    tables: TaskTables<'a>,
    queries: &'a dyn OfferQueries,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
}

impl<'a> WakeWatches<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        queries: &'a dyn OfferQueries,
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            queries,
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

            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(task.clone().looked(newest)));
            let choice = self.tables.choices.find(task.id()).await?;
            let news = match choice {
                Some(choice) => self.found_by_query(choice, &listings, &new, &mut batch).await?,
                None => new_ones(&new),
            };
            if let Some(news) = news {
                let person = self.people.find(task.person()).await?;
                let owner = person.as_ref().map_or("the shopper", Person::name);
                let told = format!("(Not from {owner}: {news})");
                let session = SessionId::task(task.id().uuid());
                batch.write(Write::Notice(NewNotice::progress(session, &told, now)));
            }

            match self.batches.commit(&batch).await {
                Ok(()) => woken += 1,
                Err(CommitError::OutdatedTask(_) | CommitError::OutdatedChoice(_)) => {}
                Err(e) => return Err(StoreError::new("wake a watch", &e.to_string())),
            }
        }

        Ok(woken)
    }

    // what is worth waking an agent that chooses for: the offers the query it left finds now and hadn't before. No model
    // is asked. One that never advised, or whose query no longer runs, is told of all that is new
    async fn found_by_query(
        &self,
        choice: Choice,
        listings: &[Listing],
        new: &[u32],
        batch: &mut Batch,
    ) -> Result<Option<String>, StoreError> {
        let Some(wake) = choice.wake() else {
            return Ok(new_ones(new));
        };
        let found = match self.queries.ask(&Sheet::offers(listings), wake.query()).await {
            Ok(found) => found.numbers().unwrap_or_default(),
            Err(QueryError::Refused(reason)) => {
                warn!(task = %choice.task(), reason, "what a watch wakes on can't be asked any more");
                return Ok(new_ones(new));
            }
            Err(QueryError::Store(error)) => return Err(error),
        };

        let (choice, news) = choice.woken_by(&found);
        if news.is_empty() {
            return Ok(None);
        }
        batch.write(Write::ChangedChoice(choice));
        let news = listings.iter().filter(|listing| news.contains(&listing.number()));
        let news = news.map(|listing| {
            let price = listing.offer().price().map_or("no price".to_owned(), ToString::to_string);
            format!(
                "#{} \"{}\", {price}",
                listing.number().value(),
                listing.title()
            )
        });

        Ok(Some(format!(
            "your query wakes_on finds now, and didn't before: {}. Read them whole, and advise anew only if one is a \
             better buy than what you told; if none is, end your turn.",
            news.collect::<Vec<_>>().join("; ")
        )))
    }
}

fn new_ones(new: &[u32]) -> Option<String> {
    if new.is_empty() {
        return None;
    }
    let numbers = new.iter().map(|number| format!("#{number}")).collect::<Vec<_>>().join(", ");

    Some(format!(
        "new while watching: {numbers}. Report the ones that would do; if none would, end your turn."
    ))
}
