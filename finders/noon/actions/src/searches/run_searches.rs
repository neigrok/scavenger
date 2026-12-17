use std::collections::{BTreeMap, BTreeSet};

use finder::broker::{Broker, OrderId};
use finder::open_orders::OpenOrder;
use finder::reservations::Reservations;
use noon_domain::search::{Query, Search};
use noon_domain::told::Told;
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
                    let sku = product.sku().as_str();

                    match delivered {
                        Ok(Delivered::Sent(slot)) => info!(%order, %slot, sku, "delivered"),
                        Ok(Delivered::Known) => {}
                        Ok(Delivered::NotOffered) => {
                            info!(%order, sku, "listed, but its page doesn't offer it within the search")
                        }
                        Ok(Delivered::OrderEnded) => {
                            ended.insert(*order);
                        }
                        Err(error) => {
                            warn!(%error, %order, sku, "the delivery failed, and waits for the search's next run")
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
    use finder::broker::BrokerError;
    use finder::testing::FakeBroker;
    use noon_domain::price::Aed;

    use super::*;
    use crate::testing::{FakeSite, chair, order, order_id};

    #[tokio::test]
    async fn a_search_two_orders_share_is_read_once_and_each_hears_only_what_is_news_to_it() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let mut told = BTreeMap::new();

        let chairs = Search::new("office chair", Some(Aed::new(200, 0)));
        let first = OpenOrder::new(order(1, None), Query::new(vec![chairs.clone()]));
        let second = OpenOrder::new(order(2, None), Query::new(vec![chairs]));
        let action = RunSearches::new(&broker, &reservations, &site);

        // one chair fits, the other is too dear
        site.list([
            chair("Z34A2D5A0CF36C8702691Z", 150),
            chair("Z3F3AF7371FDEB78AA650Z", 250),
        ])
        .await;
        action.run(&[&first], &mut told).await;

        // a little cheaper: news only to the order that hasn't heard of it
        site.list([
            chair("Z34A2D5A0CF36C8702691Z", 148),
            chair("Z3F3AF7371FDEB78AA650Z", 250),
        ])
        .await;
        action.run(&[&first, &second], &mut told).await;

        // clearly cheaper, and the other chair now fits: news to both
        site.list([
            chair("Z34A2D5A0CF36C8702691Z", 120),
            chair("Z3F3AF7371FDEB78AA650Z", 190),
        ])
        .await;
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
                (order_id(1), "Big chair, 150 AED"),
                (order_id(2), "Big chair, 148 AED"),
                (order_id(1), "Big chair, 120 AED"),
                (order_id(2), "Big chair, 120 AED"),
                (order_id(1), "Big chair, 190 AED"),
                (order_id(2), "Big chair, 190 AED"),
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

        let chairs = Search::new("office chair", None);
        let open = OpenOrder::new(order(1, None), Query::new(vec![chairs]));
        let action = RunSearches::new(&broker, &reservations, &site);

        site.list([chair("Z34A2D5A0CF36C8702691Z", 150)]).await;
        action.run(&[&open], &mut told).await;

        // the chair is posted now, but the broker's answer is lost; the run after finds it posted
        *broker.refusal.lock().await = None;
        *broker.loses_ready.lock().await = true;
        action.run(&[&open], &mut told).await;
        action.run(&[&open], &mut told).await;

        site.list([chair("Z34A2D5A0CF36C8702691Z", 149)]).await;
        action.run(&[&open], &mut told).await;

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(titles, ["Big chair, 150 AED"]);
    }

    #[tokio::test]
    async fn a_search_that_cant_be_read_is_counted_and_keeps_no_other_from_being_run() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();

        let open = OpenOrder::new(
            order(1, None),
            Query::new(vec![
                Search::new("blocked chair", None),
                Search::new("office chair", None),
            ]),
        );
        site.list([chair("Z34A2D5A0CF36C8702691Z", 150)]).await;

        let unread = RunSearches::new(&broker, &reservations, &site)
            .run(&[&open], &mut BTreeMap::new())
            .await;

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(unread, 1);
        assert_eq!(titles, ["Big chair, 150 AED"]);
    }

    #[tokio::test]
    async fn an_order_that_ended_meanwhile_costs_no_more_searches() {
        let broker = FakeBroker::refusing(BrokerError::NotActive { order: order_id(1) });
        let reservations = Reservations::new();
        let site = FakeSite::new();

        let open = OpenOrder::new(
            order(1, None),
            Query::new(vec![
                Search::new("office chair", None),
                Search::new("table chair", None),
            ]),
        );
        site.list([
            chair("Z34A2D5A0CF36C8702691Z", 150),
            chair("Z3F3AF7371FDEB78AA650Z", 190),
        ])
        .await;

        RunSearches::new(&broker, &reservations, &site).run(&[&open], &mut BTreeMap::new()).await;

        assert_eq!(*site.opened.lock().await, 1);
    }
}
