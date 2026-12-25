use shopper_domain::batch::{Batch, Write};
use shopper_domain::coverage::Coverage;
use shopper_domain::notice::NewNotice;
use shopper_domain::search::{OrderId, SearchState};
use shopper_domain::session::SessionId;
use shopper_domain::task::{Task, TaskState};
use shopper_domain::task_search::{Sought, TaskSearch};
use time::OffsetDateTime;

use crate::repositories::{Batches, PersonRepository, StoreError};
use crate::tasks::TaskTables;

// closes the searches that brought what they would, and tells their tasks so
pub struct CloseSearches<'a> {
    tables: TaskTables<'a>,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
}

impl<'a> CloseSearches<'a> {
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
        let mut closed = 0;
        for search in self.tables.searches.open().await? {
            // a watching task's looks stay open as long as the broker keeps them
            let task = self.tables.tasks.find(search.task()).await?;
            let is_watching = task.is_some_and(|task| task.state() == TaskState::Watching);
            if search.is_scheduled() && is_watching {
                continue;
            }

            if search.is_over(now) && self.close(search.order(), now).await? {
                closed += 1;
            }
        }

        Ok(closed)
    }

    // closes a search still open, and wakes its task, unless it was a look of a watching one, which is woken by what is new
    pub async fn close(&self, order: OrderId, now: OffsetDateTime) -> Result<bool, StoreError> {
        loop {
            let search = self.tables.searches.find(order).await?;
            let Some(search) = search.filter(TaskSearch::is_open) else {
                return Ok(false);
            };
            let task = self.tables.tasks.find(search.task()).await?;

            let mut batch = Batch::new();
            batch.write(Write::ChangedSearch(search.clone().closed(now)));
            if let Some(task) = task
                && !task.state().is_ended()
                && !(search.is_scheduled() && task.state() == TaskState::Watching)
                && let Ok(woken) = task.clone().woken()
            {
                batch.write(Write::Notice(self.notice(&task, &search, now).await?));
                if woken != task {
                    batch.write(Write::ChangedTask(woken));
                }
            }

            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(true),
                Err(error) if error.is_outdated() => continue,
                Err(error) => return Err(StoreError::new("close a search", &error.to_string())),
            }
        }
    }

    async fn notice(
        &self,
        task: &Task,
        search: &TaskSearch,
        now: OffsetDateTime,
    ) -> Result<NewNotice, StoreError> {
        let name = match self.people.find(task.person()).await? {
            Some(person) => person.name().to_owned(),
            None => "the shopper".to_owned(),
        };
        let text = match search.sought() {
            Sought::Listings { .. } | Sought::Report { .. }
                if search.state() == SearchState::Due =>
            {
                format!(
                    "(Not from {name}: the search for \"{}\" was cut off before anyone was asked. Place it again if it \
                     still matters.)",
                    search.sought().name()
                )
            }
            Sought::Listings { name: sought, .. } => {
                let found = self.tables.listings.count_by_order(search.order()).await?;
                let found = found
                    .into_iter()
                    .map(|(counterparty, count)| (search.order(), counterparty, count))
                    .collect::<Vec<_>>();
                let coverage = Coverage::new(std::slice::from_ref(search), &found);
                let looked = search.sources().iter().filter_map(|source| {
                    Some(format!("\n{}: \"{}\"", source.title(), source.says()?))
                });
                let looked = match looked.collect::<String>() {
                    none if none.is_empty() => none,
                    looked => format!(" How each says it looked:{looked}\n"),
                };

                format!(
                    "(Not from {name}: the search for \"{sought}\" is over. What each source brought that wasn't \
                     found before: {}.{looked})",
                    coverage.words()
                )
            }
            Sought::Report { about, reports, .. } => {
                let came = match reports.len() {
                    0 => "nothing was found".to_owned(),
                    1 => "1 report. Read it with read_reports".to_owned(),
                    many => format!("{many} reports. Read them with read_reports"),
                };
                format!("(Not from {name}: what is said about {about} is in: {came}.)")
            }
        };
        let session = SessionId::task(task.id().uuid());
        Ok(NewNotice::progress(session, &text, now))
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::search::{CounterpartyId, Source, SourceState};
    use shopper_domain::task::TaskId;
    use time::Duration;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn a_search_closes_once_its_sources_have_looked_and_its_task_hears_who_has_not() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(1));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(5)),
            john.telegram(),
            "A sofa",
            "Grey",
            asked,
        )
        .waiting();

        let placed_at = datetime!(2026-12-22 10:00 UTC);
        let order = OrderId::new(Uuid::from_u128(6));
        let big_shop = CounterpartyId::new("big-shop");
        let small_shop = CounterpartyId::new("small-shop");
        let sought = Sought::Listings {
            name: "Grey sofa".to_owned(),
            terms: "{}".to_owned(),
        };
        let search = TaskSearch::new(order, task.id(), sought, placed_at)
            .asked(&[
                Source::new(big_shop.clone(), "Big shop", SourceState::Asked),
                Source::new(small_shop.clone(), "Small shop", SourceState::Asked),
            ])
            .heard_from(&big_shop, SourceState::Done)
            .heard_from(&small_shop, SourceState::Looking);
        let place = FindingPlace::new(order, 1);
        let listing = Listing::new(
            task.id(),
            ListingNumber::new(1),
            ItemId::found(&big_shop, None, place),
            big_shop,
            place,
            "Grey sofa",
            None,
        );

        let mut batch = Batch::new();
        batch.write(Write::NewPerson(john));
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(search));
        batch.write(Write::Listing(listing));
        store.commit(&batch).await.unwrap();

        let close = CloseSearches::new(store.tables(), &store, &store);
        let early = close.run(placed_at + Duration::minutes(5)).await.unwrap();
        let late = close.run(placed_at + Duration::minutes(10)).await.unwrap();

        let notices = store.notices().await;
        let notices = notices.iter().map(|notice| notice.text()).collect::<Vec<_>>();
        assert_eq!([early, late], [0, 1]);
        assert_eq!(store.searches().await[0].state(), SearchState::Closed);
        assert_eq!(store.tasks().await[0].state(), TaskState::Working);
        assert_eq!(
            notices,
            [
                "(Not from John Doe: the search for \"Grey sofa\" is over. What each source brought that wasn't found \
                 before: Big shop: 1; Small shop: nothing so far, not finished (still looking).)"
            ]
        );
    }
}
