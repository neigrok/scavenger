use broker_domain::finder::Finder;
use broker_domain::order::{Order, OrderId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinderWithOffers {
    finder: Finder,
    active_offers: Vec<OrderId>,
}

impl FinderWithOffers {
    pub fn new(finder: Finder, active_orders: &[Order]) -> Self {
        let active_offers = active_orders
            .iter()
            .filter(|order| order.offer(finder.id()).is_some())
            .map(Order::id)
            .collect();

        Self {
            finder,
            active_offers,
        }
    }

    pub fn finder(&self) -> &Finder {
        &self.finder
    }

    pub fn active_offers(&self) -> &[OrderId] {
        &self.active_offers
    }
}
