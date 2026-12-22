use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::tell_task::TellTask;
use shopper_actions::tasks::wake_watches::WakeWatches;
use shopper_domain::batch::Write;
use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::watch::WatchCadence;
use time::Duration;
use time::macros::datetime;
use uuid::Uuid;

use crate::seeded::Seeded;

#[tokio::test]
async fn a_watching_task_is_due_once_new_listings_wake_it_or_its_person_tells_it_something() {
    let now = datetime!(2026-01-01 10:00 UTC);
    let watching = Seeded::task()
        .reported(false, 0)
        .unwrap()
        .watched(WatchCadence::Hourly, now + Duration::days(30), 0)
        .unwrap();
    let woken = Seeded::new(watching.clone().waking_at(now)).await;
    let told = Seeded::new(watching).await;

    let quiet = told.due().await;
    assert_eq!(quiet, []);

    let dubizzle = CounterpartyId::new("dubizzle");
    let place = FindingPlace::new(OrderId::new(Uuid::from_u128(7)), 1);
    let camry = Listing::new(
        woken.task.id(),
        ListingNumber::new(1),
        ItemId::found(&dubizzle, None, place),
        dubizzle,
        place,
        "Camry 2019",
        None,
    );
    woken.write(Write::Listing(camry)).await;

    let tasks = woken.database.tasks();
    let searches = woken.database.task_searches();
    let listings = woken.database.listings();
    let reports = woken.database.task_reports();
    let schedules = woken.database.watch_schedules();
    let tables = TaskTables::new(&tasks, &searches, &listings, &reports, &schedules);
    WakeWatches::new(tables, &woken.database.people(), &woken.database.batches())
        .run(now)
        .await
        .unwrap();
    assert_eq!(woken.due().await, [woken.task.id()]);

    TellTask::new(&told.database.tasks(), &told.database.batches())
        .run(
            told.john.telegram(),
            told.task.id(),
            "only 2015 and newer",
            now,
        )
        .await
        .unwrap();
    assert_eq!(told.due().await, [told.task.id()]);
}
