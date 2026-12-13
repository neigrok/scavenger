use std::collections::{BTreeMap, BTreeSet};

use dubizzle_domain::query::Query;
use dubizzle_domain::search::Search;
use finder::broker::OrderId;
use finder::open_orders::OpenOrders;
use time::OffsetDateTime;

// the searches the open orders keep hot now, and the orders each is run for. No hot order, no search
pub struct HotSearches {
    wanted: BTreeMap<Search, Vec<OrderId>>,
}

impl HotSearches {
    pub fn new(orders: &OpenOrders<Query>, now: OffsetDateTime) -> Self {
        let mut wanted = BTreeMap::<Search, Vec<OrderId>>::new();

        for open in orders.all().filter(|open| open.query().is_hot(now)) {
            for search in open.query().searches() {
                wanted.entry(search.clone()).or_default().push(open.id());
            }
        }

        Self { wanted }
    }

    pub fn searches(&self) -> BTreeSet<Search> {
        self.wanted.keys().cloned().collect()
    }

    pub fn orders(&self, search: &Search) -> &[OrderId] {
        self.wanted.get(search).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.wanted.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use dubizzle_domain::search::Section;
    use time::macros::datetime;

    use super::*;
    use crate::testing::order;

    #[test]
    fn a_search_is_hot_while_an_order_published_within_two_days_wants_it() {
        let corollas = Search::new(Section::Motors, "toyota corolla", None, None);
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let mut orders = OpenOrders::new();

        let fresh = order(1, "40000");
        let shared = order(2, "40000");
        let stale = order(3, "900");

        orders.open(
            fresh.clone(),
            Query::new(vec![corollas.clone()], datetime!(2026-12-15 12:00 UTC)),
        );
        orders.open(
            shared.clone(),
            Query::new(vec![corollas.clone()], datetime!(2026-12-14 12:00 UTC)),
        );
        orders.open(
            stale,
            Query::new(vec![sofas], datetime!(2026-12-13 12:00 UTC)),
        );

        let hot = HotSearches::new(&orders, datetime!(2026-12-13 13:00 UTC));

        assert_eq!(hot.searches(), BTreeSet::from([corollas.clone()]));
        assert_eq!(hot.orders(&corollas), [fresh.id(), shared.id()]);
    }
}
