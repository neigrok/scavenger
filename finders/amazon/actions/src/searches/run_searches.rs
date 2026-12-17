use std::collections::{BTreeMap, BTreeSet};

use amazon_domain::search::{Query, Search};
use amazon_domain::told::Told;
use finder::broker::{Broker, OrderId};
use finder::open_orders::OpenOrder;
use finder::reservations::Reservations;
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::deliveries::deliver_product::{DeliverProduct, Delivered};
use crate::site::Site;

// runs the searches of the orders given, each once however many orders want it, and hands each order what is
// news to it. A delivery that failed is still news the next time the search is run. Answers how many of the
// searches couldn't be read
pub struct RunSearches<'a> {
    site: &'a dyn Site,
    deliver: DeliverProduct<'a>,
}

impl<'a> RunSearches<'a> {
    pub fn new(broker: &'a dyn Broker, reservations: &'a Reservations, site: &'a dyn Site) -> Self {
        Self {
            site,
            deliver: DeliverProduct::new(broker, reservations, site),
        }
    }

    pub async fn run(
        &self,
        orders: &[&OpenOrder<Query>],
        told: &mut BTreeMap<OrderId, Told>,
    ) -> usize {
        let mut wanted = BTreeMap::<&Search, Vec<OrderId>>::new();

        for open in orders {
            for search in open.query().searches() {
                wanted.entry(search).or_default().push(open.id());
            }
        }

        let mut ended = BTreeSet::new();
        let mut unread = 0;

        for (search, orders) in wanted {
            let listed = match self.site.search(search).await {
                Ok(listed) => listed,
                Err(error) => {
                    warn!(%error, search = search.describe(), "the search can't be read");
                    unread += 1;
                    continue;
                }
            };

            let best = search.best(&listed);

            info!(
                search = search.describe(),
                listed = listed.len(),
                taken = best.len(),
                "read"
            );

            for product in best {
                for order in &orders {
                    if ended.contains(order) {
                        continue;
                    }

                    let told = told.entry(*order).or_default();
                    let delivered = self
                        .deliver
                        .run(*order, search, product, told, OffsetDateTime::now_utc())
                        .await;
                    let asin = product.asin().as_str();

                    match delivered {
                        Ok(Delivered::Sent(slot)) => info!(%order, %slot, asin, "delivered"),
                        Ok(Delivered::Known) => {}
                        Ok(Delivered::NotOffered) => {
                            info!(%order, asin, "listed, but its page doesn't offer it within the search")
                        }
                        Ok(Delivered::OrderEnded) => {
                            ended.insert(*order);
                        }
                        Err(error) => {
                            warn!(%error, %order, asin, "the delivery failed, and waits for the search's next run")
                        }
                    }
                }
            }
        }

        unread
    }
}

#[cfg(test)]
mod tests {
    use amazon_domain::price::Aed;
    use finder::broker::BrokerError;
    use finder::testing::FakeBroker;

    use super::*;
    use crate::testing::{FakeSite, lamp, order, order_id};

    #[tokio::test]
    async fn a_search_two_orders_share_is_read_once_and_each_hears_only_what_is_news_to_it() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let mut told = BTreeMap::new();

        let lamps = Search::new("floor lamp", Some(Aed::new(200, 0)));
        let first = OpenOrder::new(order(1, None), Query::new(vec![lamps.clone()]));
        let second = OpenOrder::new(order(2, None), Query::new(vec![lamps]));

        let action = RunSearches::new(&broker, &reservations, &site);

        // one lamp fits, the other is too dear
        site.list([lamp("B000000001", 150), lamp("B000000002", 250)]).await;
        action.run(&[&first], &mut told).await;

        // a little cheaper: news only to the order that hasn't heard of it
        site.list([lamp("B000000001", 148), lamp("B000000002", 250)]).await;
        action.run(&[&first, &second], &mut told).await;

        // clearly cheaper, and the other lamp now fits: news to both
        site.list([lamp("B000000001", 120), lamp("B000000002", 190)]).await;
        action.run(&[&first, &second], &mut told).await;

        let readies = broker.readies.lock().await;
        let delivered = readies
            .iter()
            .map(|(order, _, envelope)| (*order, envelope.title()))
            .collect::<Vec<_>>();

        assert_eq!(*site.searched.lock().await, 3);
        assert_eq!(
            delivered,
            [
                (order_id(1), "Big lamp, 150 AED"),
                (order_id(2), "Big lamp, 148 AED"),
                (order_id(1), "Big lamp, 120 AED"),
                (order_id(2), "Big lamp, 120 AED"),
                (order_id(1), "Big lamp, 190 AED"),
                (order_id(2), "Big lamp, 190 AED"),
            ]
        );
    }

    #[tokio::test]
    async fn a_delivery_that_failed_is_made_on_the_next_run_and_one_unheard_of_is_not_repeated() {
        let broker = FakeBroker::refusing(BrokerError::Unreachable {
            reason: "the broker restarts".to_owned(),
        });
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let mut told = BTreeMap::new();

        let lamps = Search::new("floor lamp", None);
        let open = OpenOrder::new(order(1, None), Query::new(vec![lamps]));
        let action = RunSearches::new(&broker, &reservations, &site);

        site.list([lamp("B000000001", 150)]).await;
        action.run(&[&open], &mut told).await;

        // the lamp is posted now, but the broker's answer is lost; the run after finds it posted
        *broker.refusal.lock().await = None;
        *broker.loses_ready.lock().await = true;
        action.run(&[&open], &mut told).await;
        action.run(&[&open], &mut told).await;

        site.list([lamp("B000000001", 149)]).await;
        action.run(&[&open], &mut told).await;

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(titles, ["Big lamp, 150 AED"]);
    }

    #[tokio::test]
    async fn a_search_that_cant_be_read_is_counted_and_keeps_no_other_from_being_run() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();

        let open = OpenOrder::new(
            order(1, None),
            Query::new(vec![
                Search::new("blocked lamp", None),
                Search::new("floor lamp", None),
            ]),
        );
        site.list([lamp("B000000001", 150)]).await;

        let unread = RunSearches::new(&broker, &reservations, &site)
            .run(&[&open], &mut BTreeMap::new())
            .await;

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(unread, 1);
        assert_eq!(titles, ["Big lamp, 150 AED"]);
    }

    #[tokio::test]
    async fn an_order_that_ended_meanwhile_costs_no_more_pages() {
        let broker = FakeBroker::refusing(BrokerError::NotActive { order: order_id(1) });
        let reservations = Reservations::new();
        let site = FakeSite::new();

        let open = OpenOrder::new(
            order(1, None),
            Query::new(vec![
                Search::new("floor lamp", None),
                Search::new("table lamp", None),
            ]),
        );
        site.list([lamp("B000000001", 150), lamp("B000000002", 190)]).await;

        RunSearches::new(&broker, &reservations, &site).run(&[&open], &mut BTreeMap::new()).await;

        assert_eq!(*site.opened.lock().await, 1);
    }
}
