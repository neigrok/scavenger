use broker_domain::order::{Order, OrderState};
use broker_domain::thread::Thread;

use crate::repositories::{Listed, OrderFilter, Page, Serves};
use crate::store::{AsOf, Store, StoreError};

pub struct ListThreads<'a> {
    store: &'a dyn Store,
}

impl<'a> ListThreads<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    // a page of the orders that serve none, in publishing order, each with every order below it
    pub async fn run(
        &self,
        state: Option<OrderState>,
        page: Page,
    ) -> Result<AsOf<Listed<Thread>>, StoreError> {
        let snapshot = self.store.read().await?;

        let starters_filter = OrderFilter {
            state,
            serves: Serves::Nothing,
            ..OrderFilter::default()
        };
        let starters = snapshot.orders().list(&starters_filter, snapshot.now(), page).await?;
        let starter_ids = starters.items().iter().map(Order::id).collect::<Vec<_>>();
        let below = snapshot.orders().list_below(&starter_ids).await?;

        let total = starters.total();
        let threads = Thread::all(starters.into_items(), below);

        Ok(AsOf::new(
            Listed::new(threads, total),
            snapshot.events_seq(),
            snapshot.now(),
        ))
    }
}
