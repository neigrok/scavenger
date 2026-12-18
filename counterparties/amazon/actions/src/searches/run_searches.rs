use std::time::Duration;

use amazon_domain::search::Query;
use amazon_domain::told::Told;
use async_trait::async_trait;
use counterparty::taking::courier::Courier;
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use futures_util::{StreamExt, stream};
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::deliveries::deliver_product::{DeliverProduct, DeliverProductError, Delivered};
use crate::site::{Site, SiteError};

// so many of an order's products are on their way at once. How many pages the site is asked for at once, for every order
// together, is the site's to say
const AT_ONCE: usize = 6;

// looks for an order on Amazon: runs each of its searches, and brings it what is news to it, then again and again. No
// open order, no search
pub struct RunSearches<'a> {
    site: &'a dyn Site,
    every: Duration,
}

impl<'a> RunSearches<'a> {
    pub fn new(site: &'a dyn Site, every: Duration) -> Self {
        Self { site, every }
    }
}

#[async_trait]
impl Look<Query, Told> for RunSearches<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Query>,
        told: &mut Told,
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        let id = order.id();
        let deliver = DeliverProduct::new(self.site);
        let mut searches_missed = 0;
        let mut products_missed = 0;

        for search in order.query().searches() {
            let listed = match self.site.search(search).await {
                Ok(listed) => listed,
                Err(error) => {
                    warn!(%error, order = %id, search = search.describe(), "the search can't be read");
                    searches_missed += 1;
                    continue;
                }
            };

            let best = search.best(&listed);

            info!(
                order = %id,
                search = search.describe(),
                listed = listed.len(),
                taken = best.len(),
                "read"
            );

            let told_before = told.clone();
            let mut deliveries = stream::iter(best.into_iter().cloned())
                .map(async |product| {
                    let now = OffsetDateTime::now_utc();
                    let delivered = deliver.run(search, &product, &told_before, courier, now).await;

                    (product, delivered)
                })
                .buffer_unordered(AT_ONCE);

            while let Some((product, delivered)) = deliveries.next().await {
                let asin = product.asin().as_str();

                match delivered {
                    Ok(Delivered::Sent(slot, shown)) => {
                        info!(order = %id, %slot, asin, "delivered");
                        told.tell(&shown);
                    }
                    Ok(Delivered::Held(shown)) => told.tell(&shown),
                    Ok(Delivered::Known) => {}
                    Ok(Delivered::NotOffered) => {
                        info!(order = %id, asin, "listed, but its page doesn't offer it within the search")
                    }
                    Err(DeliverProductError::Broker(error)) if error.closed_order() => {
                        return Err(error.into());
                    }
                    // a page that no longer reads won't read at the next look either
                    Err(DeliverProductError::Site(error @ SiteError::Changed { .. })) => {
                        warn!(%error, order = %id, asin, "the product is passed over")
                    }
                    Err(error) => {
                        warn!(%error, order = %id, asin, "the delivery failed, and waits for the next look");
                        products_missed += 1;
                    }
                }
            }
        }

        if searches_missed + products_missed > 0 {
            return Err(LookError::new(&format!(
                "searches missed: {searches_missed}, products missed: {products_missed}"
            )));
        }

        Ok(Again::After(self.every))
    }
}

#[cfg(test)]
mod tests {
    use amazon_domain::price::Aed;
    use amazon_domain::search::Search;
    use counterparty::taking::broker::BrokerError;
    use counterparty::taking::testing::FakeBroker;

    use super::*;
    use crate::testing::{FakeSite, lamp, order, order_id};

    #[tokio::test]
    async fn an_order_hears_of_a_product_once_and_again_when_it_is_clearly_cheaper() {
        let broker = FakeBroker::new();
        let site = FakeSite::new();
        let mut told = Told::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        let lamps = Search::new("floor lamp", Some(Aed::new(200, 0)));
        let open = OpenOrder::new(order(1, None), Query::new(vec![lamps]));
        let hourly = Duration::from_secs(3600);
        let look = RunSearches::new(&site, hourly);

        // one lamp fits and the other is too dear, then it is a little cheaper, then clearly cheaper and both fit
        for (first, second) in [(150, 250), (148, 250), (120, 190)] {
            site.list([lamp("B000000001", first), lamp("B000000002", second)]).await;

            let again = look.look(&open, &mut told, &courier).await.unwrap();
            assert!(matches!(again, Again::After(every) if every == hourly));
        }

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(
            titles,
            [
                "Big lamp, 150 AED",
                "Big lamp, 120 AED",
                "Big lamp, 190 AED"
            ]
        );
    }

    #[tokio::test]
    async fn a_delivery_that_failed_is_made_at_the_next_look_and_one_unheard_of_is_not_repeated() {
        let broker = FakeBroker::refusing(BrokerError::Unreachable {
            reason: "the broker restarts".to_owned(),
        });
        let site = FakeSite::new();
        let mut told = Told::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        let lamps = Search::new("floor lamp", None);
        let open = OpenOrder::new(order(1, None), Query::new(vec![lamps]));
        let look = RunSearches::new(&site, Duration::from_secs(3600));

        site.list([lamp("B000000001", 150)]).await;
        let refused = look.look(&open, &mut told, &courier).await;

        // the lamp is posted now, but the broker's answer is lost; the look after finds it posted
        *broker.refusal.lock().await = None;
        *broker.loses_ready.lock().await = true;
        let unheard_of = look.look(&open, &mut told, &courier).await;
        let found_posted = look.look(&open, &mut told, &courier).await;

        site.list([lamp("B000000001", 149)]).await;
        look.look(&open, &mut told, &courier).await.unwrap();

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(
            [refused.is_ok(), unheard_of.is_ok(), found_posted.is_ok()],
            [false, false, true]
        );
        assert_eq!(titles, ["Big lamp, 150 AED"]);
    }

    #[tokio::test]
    async fn a_search_that_cant_be_read_is_missed_and_keeps_no_other_from_being_run() {
        let broker = FakeBroker::new();
        let site = FakeSite::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        let open = OpenOrder::new(
            order(1, None),
            Query::new(vec![
                Search::new("blocked lamp", None),
                Search::new("floor lamp", None),
            ]),
        );
        site.list([lamp("B000000001", 150)]).await;

        let looked = RunSearches::new(&site, Duration::from_secs(3600))
            .look(&open, &mut Told::new(), &courier)
            .await;

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(
            looked.unwrap_err(),
            LookError::new("searches missed: 1, products missed: 0")
        );
        assert_eq!(titles, ["Big lamp, 150 AED"]);
    }

    #[tokio::test]
    async fn an_order_that_ended_meanwhile_costs_no_more_pages() {
        let broker = FakeBroker::refusing(BrokerError::NotActive { order: order_id(1) });
        let site = FakeSite::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        let lamps = Search::new("floor lamp", None);
        let open = OpenOrder::new(order(1, None), Query::new(vec![lamps]));
        site.list([lamp("B000000001", 150), lamp("B000000002", 190)]).await;

        let looked = RunSearches::new(&site, Duration::from_secs(3600))
            .look(&open, &mut Told::new(), &courier)
            .await;

        assert!(looked.is_err());
        assert_eq!(*site.opened.lock().await, 1);
    }
}
