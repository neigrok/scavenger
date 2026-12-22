use async_trait::async_trait;
use counterparty::placing::ids::{ClientId, OrderId as BrokerOrder};
use counterparty::placing::port::{Broker, Connection};
use counterparty::placing::testing::{FakeBroker, FakeFinding};
use shopper_actions::log::follow_tasks::FollowTasks;
use shopper_actions::repositories::{
    Batches, CommitError, CursorRepository, ListingRepository, TaskRepository, TaskSearchRepository,
};
use shopper_actions::searches::close_searches::CloseSearches;
use shopper_actions::tasks::TaskTables;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::search::{CounterpartyId, OrderId, SearchState, SourceState};
use shopper_domain::task::TaskState;
use shopper_domain::task_search::{Sought, TaskSearch};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::seeded::Seeded;

fn camry_search(seeded: &Seeded, now: OffsetDateTime) -> TaskSearch {
    let sought = Sought::Listings {
        name: "Camry".to_owned(),
        terms: "{}".to_owned(),
    };

    TaskSearch::new(
        OrderId::new(Uuid::from_u128(7)),
        seeded.task.id(),
        sought,
        now,
    )
}

#[tokio::test]
async fn a_search_that_was_never_asked_is_over_in_time_and_lets_its_task_go_on() {
    let seeded = Seeded::new(Seeded::task().waiting()).await;
    let now = datetime!(2026-01-01 10:00 UTC);
    seeded.write(Write::NewSearch(camry_search(&seeded, now))).await;
    let tasks = seeded.database.tasks();
    let searches = seeded.database.task_searches();
    let listings = seeded.database.listings();
    let reports = seeded.database.task_reports();
    let schedules = seeded.database.watch_schedules();
    let tables = TaskTables::new(&tasks, &searches, &listings, &reports, &schedules);

    let closed = CloseSearches::new(
        tables,
        &seeded.database.people(),
        &seeded.database.batches(),
    )
    .run(now + Duration::days(1))
    .await
    .unwrap();

    let task = tasks.find(seeded.task.id()).await.unwrap().unwrap();
    assert_eq!(closed, 1);
    assert_eq!(task.state(), TaskState::Working);
    assert_eq!(seeded.due().await, [task.id()]);
}

// closes every open search just before a listing is kept, as the closing loop may
struct ClosingFirst<'a> {
    batches: &'a dyn Batches,
    searches: &'a dyn TaskSearchRepository,
    now: OffsetDateTime,
}

#[async_trait]
impl Batches for ClosingFirst<'_> {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        if batch.writes().iter().any(|write| matches!(write, Write::Listing(_))) {
            for search in self.searches.open().await? {
                let mut closing = Batch::new();
                closing.write(Write::ChangedSearch(search.closed(self.now)));
                self.batches.commit(&closing).await?;
            }
        }

        self.batches.commit(batch).await
    }
}

#[tokio::test]
async fn a_listing_that_comes_as_its_search_closes_is_passed_over_and_the_log_is_followed_on() {
    let seeded = Seeded::new(Seeded::task().waiting()).await;
    let now = datetime!(2026-01-01 10:00 UTC);
    let dubizzle = CounterpartyId::new("dubizzle");
    let failing = SourceState::Failing {
        reason: "timeout".to_owned(),
    };
    let search = camry_search(&seeded, now)
        .asked(&[(dubizzle.clone(), "Dubizzle".to_owned())])
        .heard_from(&dubizzle, failing);
    seeded.write(Write::NewSearch(search.clone())).await;

    let connection = Connection::new(
        "http://broker.test/".parse().unwrap(),
        ClientId::new("shopper".to_owned()),
    );
    let broker = FakeBroker::new(connection, Vec::new());
    let cursor = seeded.database.cursor();
    cursor.put(&broker.log_end().await.unwrap()).await.unwrap();
    let order = BrokerOrder::new(search.order().uuid());
    broker.post(&FakeFinding::new("dubizzle", order, 1, "Camry 2019").with_reference("r1")).await;

    let tasks = seeded.database.tasks();
    let searches = seeded.database.task_searches();
    let listings = seeded.database.listings();
    let reports = seeded.database.task_reports();
    let schedules = seeded.database.watch_schedules();
    let tables = TaskTables::new(&tasks, &searches, &listings, &reports, &schedules);
    let batches = seeded.database.batches();
    let people = seeded.database.people();
    let closing_first = ClosingFirst {
        batches: &batches,
        searches: &searches,
        now,
    };

    FollowTasks::new(&broker, &cursor, tables, &people, &closing_first).run(now).await.unwrap();

    let read = cursor.find().await.unwrap();
    let kept = listings.by_task(seeded.task.id()).await.unwrap();
    let search = searches.find(search.order()).await.unwrap().unwrap();
    assert_eq!(read, Some(broker.log_end().await.unwrap()));
    assert_eq!(kept, []);
    assert_eq!(search.state(), SearchState::Closed);
}
