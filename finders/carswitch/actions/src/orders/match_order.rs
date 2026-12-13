use carswitch_domain::ad::Ad;
use carswitch_domain::index::Index;
use carswitch_domain::query::CarQuery;
use finder::broker::OrderId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    ad: Ad,
    orders: Vec<OrderId>,
}

impl Delivery {
    pub fn new(ad: Ad, orders: Vec<OrderId>) -> Self {
        Self { ad, orders }
    }

    pub fn ad(&self) -> &Ad {
        &self.ad
    }

    pub fn orders(&self) -> &[OrderId] {
        &self.orders
    }
}

pub struct MatchOrder<'a> {
    index: &'a Index,
}

impl<'a> MatchOrder<'a> {
    pub fn new(index: &'a Index) -> Self {
        Self { index }
    }

    pub fn for_order(&self, order: OrderId, query: &CarQuery) -> Vec<Delivery> {
        self.index
            .ads()
            .filter(|ad| query.admits(ad))
            .map(|ad| Delivery::new(ad.clone(), vec![order]))
            .collect()
    }

    pub fn for_ad(&self, ad: &Ad, orders: &[(OrderId, CarQuery)]) -> Option<Delivery> {
        let passing = orders
            .iter()
            .filter(|(_, query)| query.admits(ad))
            .map(|(order, _)| *order)
            .collect::<Vec<_>>();

        if passing.is_empty() {
            return None;
        }

        Some(Delivery::new(ad.clone(), passing))
    }
}
