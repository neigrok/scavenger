use std::collections::BTreeSet;

use shopper_domain::batch::Write;
use shopper_domain::listing::ItemId;
use shopper_domain::market::shelf::{Roll, Shelf};
use shopper_domain::search::CounterpartyId;
use shopper_domain::watch::{WatchCadence, WatchId, WatchSchedule};
use time::Duration;
use time::macros::datetime;
use uuid::Uuid;

use crate::seeded::{Seeded, TaskStores};

#[tokio::test]
async fn a_shelf_is_read_back_as_it_was_kept_and_knows_a_roll_it_was_told_before() {
    let first_look = datetime!(2026-01-01 10:00:00.123456789 UTC);
    let watching = Seeded::task()
        .reported(false, 0)
        .unwrap()
        .watched(WatchCadence::Daily, first_look + Duration::days(30), 0)
        .unwrap()
        .market_told(datetime!(2026-01-01 9:00 UTC));
    let seeded = Seeded::new(watching.clone()).await;

    let watch = WatchId::new(Uuid::from_u128(7));
    let schedule = WatchSchedule::new(watch, watching.id(), "Camry", "{}", WatchCadence::Daily);
    seeded.write(Write::NewWatch(schedule)).await;

    let big_shop = CounterpartyId::new("big-shop");
    let roll = |items: &[u128], look: i32| {
        let items = items.iter().map(|item| ItemId::new(Uuid::from_u128(*item)));

        Roll::new(
            items.collect::<BTreeSet<_>>(),
            true,
            first_look + Duration::DAY * look,
        )
    };
    // the first is listed, the second gone and the third missed
    let shelf = Shelf::new(watch, watching.id(), big_shop.clone(), &roll(&[1, 2, 3], 0))
        .with_roll(&roll(&[1, 3], 1))
        .with_roll(&roll(&[1], 2));
    seeded.write(Write::Shelf(shelf.clone())).await;

    let stores = TaskStores::new(&seeded.database);
    let found = stores.tables().shelves.find(watch, &big_shop).await.unwrap().unwrap();
    let of_task = stores.tables().shelves.by_task(watching.id()).await.unwrap();
    let task = stores.tables().tasks.find(watching.id()).await.unwrap().unwrap();

    assert_eq!(found, shelf);
    assert_eq!(of_task, std::slice::from_ref(&shelf));
    assert_eq!(found.with_roll(&roll(&[1], 2)), shelf);
    assert_eq!(task.market_told_at(), watching.market_told_at());
}
