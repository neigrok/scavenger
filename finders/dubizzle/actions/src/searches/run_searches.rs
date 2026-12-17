use std::time::Duration;

use async_trait::async_trait;
use dubizzle_domain::finds::Finds;
use dubizzle_domain::query::Query;
use finder::courier::Courier;
use finder::look::{Again, Look, LookError};
use finder::open_orders::OpenOrder;
use futures_util::{StreamExt, stream};
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::deliveries::deliver_listing::{DeliverListing, DeliverListingError, Delivered};
use crate::searches::read_search::ReadSearch;
use crate::site::{Site, SiteError};

// so many of an order's listings are on their way at once. How many pages the site is asked for at once, for every order
// together, is the site's to say
const AT_ONCE: usize = 6;

// looks for an order on Dubizzle: reads each of its searches, and brings it what they found that's new, then again and
// again while it is hot. No open order, no search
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
impl Look<Query, Finds> for RunSearches<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Query>,
        finds: &mut Finds,
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        let id = order.id();
        let deliver = DeliverListing::new(self.site);
        let mut searches_missed = 0;
        let mut listings_missed = 0;

        for search in order.query().searches() {
            match ReadSearch::new(self.site).run(search, finds).await {
                Ok(read) => finds.add(search, &read),
                Err(error) => {
                    warn!(%error, order = %id, search = search.describe(), "the search can't be read");
                    searches_missed += 1;
                }
            }

            let owed = finds.take_owed(search);

            if !owed.is_empty() {
                info!(order = %id, search = search.describe(), listings = owed.len(), "found");
            }

            let mut deliveries = stream::iter(owed)
                .map(async |listing| {
                    let now = OffsetDateTime::now_utc();
                    let delivered = deliver.run(search, &listing, courier, now).await;

                    (listing, delivered)
                })
                .buffer_unordered(AT_ONCE);

            while let Some((listing, delivered)) = deliveries.next().await {
                match delivered {
                    Ok(Delivered::Sent(slot)) => {
                        info!(order = %id, %slot, listing = listing.url(), "delivered")
                    }
                    Ok(Delivered::Held | Delivered::Moot) => {}
                    Err(DeliverListingError::Broker(error)) if error.closed_order() => {
                        return Err(error.into());
                    }
                    // a page that no longer reads won't read at the next look either
                    Err(DeliverListingError::Site(error @ SiteError::Changed { .. })) => {
                        warn!(%error, order = %id, listing = listing.url(), "the listing is passed over")
                    }
                    Err(error) => {
                        warn!(%error, order = %id, listing = listing.url(), "the delivery failed, and waits for the next look");
                        finds.owe(search, listing);
                        listings_missed += 1;
                    }
                }
            }
        }

        if searches_missed + listings_missed > 0 {
            return Err(LookError::new(&format!(
                "searches missed: {searches_missed}, listings missed: {listings_missed}"
            )));
        }

        if !order.query().is_hot(OffsetDateTime::now_utc()) {
            return Ok(Again::Never);
        }

        Ok(Again::After(self.every))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use dubizzle_domain::listing::ListingPage;
    use dubizzle_domain::search::{Search, Section};
    use finder::broker::BrokerError;
    use finder::testing::FakeBroker;
    use time::macros::datetime;

    use super::*;
    use crate::site::Found;
    use crate::testing::{FakeSite, listing, order, order_id};

    #[tokio::test]
    async fn an_order_gets_what_is_new_to_it_at_each_look_and_what_failed_at_the_next() {
        let broker = FakeBroker::refusing(BrokerError::Unreachable {
            reason: "the broker restarts".to_owned(),
        });
        let site = FakeSite::new();
        let mut finds = Finds::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let long_past = datetime!(2026-01-01 12:00 UTC);
        let open = OpenOrder::new(order(1, "1000"), Query::new(vec![sofas], long_past));
        let look = RunSearches::new(&site, Duration::from_secs(600));

        for sofa in [listing("101", 900), listing("102", 800)] {
            let page = ListingPage::new(sofa.clone(), "", BTreeMap::new(), Vec::new());
            site.pages_of_listings.lock().await.insert(sofa.id().clone(), page);
        }

        *site.pages.lock().await = vec![Found::new(vec![listing("101", 900)], true)];
        let refused = look.look(&open, &mut finds, &courier).await;

        *broker.refusal.lock().await = None;
        *site.pages.lock().await = vec![Found::new(
            vec![listing("102", 800), listing("101", 900)],
            true,
        )];
        let whole = look.look(&open, &mut finds, &courier).await;
        look.look(&open, &mut finds, &courier).await.unwrap();

        let readies = broker.readies.lock().await;
        let references =
            readies.iter().map(|(_, _, envelope)| envelope.reference()).collect::<Vec<_>>();

        assert_eq!(
            refused.unwrap_err(),
            LookError::new("searches missed: 0, listings missed: 1")
        );
        assert!(matches!(whole, Ok(Again::Never)));
        assert_eq!(references, [Some("101"), Some("102")]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_orders_listings_are_brought_six_at_a_time() {
        let broker = FakeBroker::new();
        let site = FakeSite {
            a_page_takes: Duration::from_secs(1),
            ..FakeSite::default()
        };
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let long_past = datetime!(2026-01-01 12:00 UTC);
        let open = OpenOrder::new(order(1, "1000"), Query::new(vec![sofas], long_past));

        let listed = (101..=112).map(|id: u64| listing(&id.to_string(), 900)).collect::<Vec<_>>();
        for sofa in &listed {
            let page = ListingPage::new(sofa.clone(), "", BTreeMap::new(), Vec::new());
            site.pages_of_listings.lock().await.insert(sofa.id().clone(), page);
        }
        *site.pages.lock().await = vec![Found::new(listed, true)];

        let started = tokio::time::Instant::now();
        RunSearches::new(&site, Duration::from_secs(600))
            .look(&open, &mut Finds::new(), &courier)
            .await
            .unwrap();

        // twelve pages, a second each
        assert_eq!(broker.readies.lock().await.len(), 12);
        assert_eq!(started.elapsed(), Duration::from_secs(2));
    }
}
