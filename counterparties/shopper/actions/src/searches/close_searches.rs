use shopper_domain::batch::{Batch, Write};
use shopper_domain::notice::NewNotice;
use shopper_domain::search::{OrderId, SearchState};
use shopper_domain::session::SessionId;
use shopper_domain::task::{Task, TaskState};
use shopper_domain::task_search::{Sought, TaskSearch};
use time::{Duration, OffsetDateTime};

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

            if self.is_over(&search, now).await? && self.close(search.order(), now).await? {
                closed += 1;
            }
        }

        Ok(closed)
    }

    async fn is_over(&self, search: &TaskSearch, now: OffsetDateTime) -> Result<bool, StoreError> {
        if search.is_done() && !search.is_scheduled() {
            return Ok(true);
        }

        let age = now - search.placed_at();
        let has_found = match search.sought() {
            Sought::Market { .. } => return Ok(age >= Duration::seconds(90)),
            Sought::Listings { .. } => {
                !self.tables.listings.count_by_order(search.order()).await?.is_empty()
            }
            Sought::Report { reports, .. } => !reports.is_empty(),
        };

        Ok(age >= Duration::minutes(3) || (has_found && age >= Duration::seconds(40)))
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
            Sought::Listings { .. } | Sought::Market { .. } | Sought::Report { .. }
                if search.state() == SearchState::Due =>
            {
                format!(
                    "(Not from {name}: the search for \"{}\" was cut off before anyone was asked. Place it again if it \
                     still matters.)",
                    search.sought().name()
                )
            }
            Sought::Listings {
                name: search_name, ..
            } => {
                let counts = self.tables.listings.count_by_order(search.order()).await?;
                let total: usize = counts.iter().map(|(_, count)| count).sum();
                let titles = search
                    .sources()
                    .iter()
                    .map(|source| (source.counterparty().clone(), source.title().to_owned()))
                    .collect::<Vec<_>>();
                if total == 0 {
                    format!(
                        "(Not from {name}: the search for \"{search_name}\" is over: nothing was found.)"
                    )
                } else {
                    let parts = counts
                        .iter()
                        .map(|(counterparty, count)| {
                            let title = titles
                                .iter()
                                .find(|(id, _)| id == counterparty)
                                .map(|(_, title)| title.as_str())
                                .unwrap_or(counterparty.as_str());
                            format!("{count} from {title}")
                        })
                        .collect::<Vec<_>>();
                    let joined = match parts.as_slice() {
                        [one] => one.clone(),
                        many => format!(
                            "{} and {}",
                            many[..many.len() - 1].join(", "),
                            many[many.len() - 1]
                        ),
                    };
                    let noun = if total == 1 { "listing" } else { "listings" };
                    format!(
                        "(Not from {name}: the search for \"{search_name}\" is over: {total} {noun}, {joined}.)"
                    )
                }
            }
            Sought::Market { segment } => format!(
                "(Not from {name}: the market of {} is over; read it with read_market.)",
                segment.json()
            ),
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
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::session::SessionId;
    use shopper_domain::task::{Task, TaskId, TaskState};
    use shopper_domain::task_search::{Sought, TaskSearch};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::repositories::Batches;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn a_listings_search_with_a_finding_is_over_after_forty_seconds_and_wakes_its_waiting_task()
     {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(1));
        let task = Task::new(
            TaskId::new(Uuid::from_u128(5)),
            john.telegram(),
            "A Camry",
            "Under 80k",
            asked,
        )
        .waiting();
        let placed_at = datetime!(2026-12-22 10:00 UTC);
        let order = OrderId::new(Uuid::from_u128(6));
        let dubizzle = CounterpartyId::new("dubizzle");
        let search = TaskSearch::new(
            order,
            task.id(),
            Sought::Listings {
                name: "Toyota Camry".to_owned(),
                terms: "{}".to_owned(),
            },
            placed_at,
        )
        .asked(&[(dubizzle.clone(), "Dubizzle".to_owned())]);
        let place = FindingPlace::new(order, 1);
        let listing = Listing::new(
            task.id(),
            ListingNumber::new(1),
            ItemId::found(&dubizzle, None, place),
            dubizzle,
            place,
            "Toyota Camry 2019",
            None,
        );
        let mut batch = Batch::new();
        batch.write(Write::NewPerson(john.clone()));
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSearch(search));
        batch.write(Write::Listing(listing));
        store.commit(&batch).await.unwrap();
        let close = CloseSearches::new(
            TaskTables::new(&store, &store, &store, &store, &store),
            &store,
            &store,
        );
        let now = placed_at + Duration::seconds(41);

        let closed = close.run(now).await.unwrap();

        assert_eq!(closed, 1);
        let search =
            crate::repositories::TaskSearchRepository::find(&store, order).await.unwrap().unwrap();
        assert_eq!(search.state(), shopper_domain::search::SearchState::Closed);
        let task =
            crate::repositories::TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(task.state(), TaskState::Working);
        let notices = store.notices().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].session(), SessionId::task(task.id().uuid()));
        assert_eq!(
            notices[0].text(),
            "(Not from John Doe: the search for \"Toyota Camry\" is over: 1 listing, 1 from Dubizzle.)"
        );
    }
}
