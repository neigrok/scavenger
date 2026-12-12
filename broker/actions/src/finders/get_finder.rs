use broker_domain::client::ClientId;
use broker_domain::finder::Finder;
use broker_domain::order::{Order, OrderId};

use crate::store::{AsOf, Store, StoreError};

pub struct GetFinder<'a> {
    store: &'a dyn Store,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinderWithOffers {
    pub finder: Finder,
    pub active_offers: Vec<OrderId>,
}

impl<'a> GetFinder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: &ClientId) -> Result<Option<AsOf<FinderWithOffers>>, StoreError> {
        let snapshot = self.store.read().await?;

        let Some(finder) = snapshot.finders().find(id).await? else {
            return Ok(None);
        };
        let active = snapshot.orders().list_active(snapshot.now()).await?;
        let active_offers =
            active.iter().filter(|order| order.offer(id).is_some()).map(Order::id).collect();

        let found = FinderWithOffers {
            finder,
            active_offers,
        };
        Ok(Some(AsOf::new(
            found,
            snapshot.events_seq(),
            snapshot.now(),
        )))
    }
}
