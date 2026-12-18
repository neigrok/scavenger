use broker_domain::counterparty::Counterparty;
use broker_domain::order::{Order, OrderId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterpartyWithOffers {
    counterparty: Counterparty,
    active_offers: Vec<OrderId>,
}

impl CounterpartyWithOffers {
    pub fn new(counterparty: Counterparty, active_orders: &[Order]) -> Self {
        let active_offers = active_orders
            .iter()
            .filter(|order| order.offer(counterparty.id()).is_some())
            .map(Order::id)
            .collect();

        Self {
            counterparty,
            active_offers,
        }
    }

    pub fn counterparty(&self) -> &Counterparty {
        &self.counterparty
    }

    pub fn active_offers(&self) -> &[OrderId] {
        &self.active_offers
    }
}
