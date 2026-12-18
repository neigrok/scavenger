use std::collections::BTreeMap;

use counterparty::taking::broker::OrderId;
use counterparty::taking::courier::{self, Courier, Parcel};
use counterparty::taking::look::{Again, LookError};
use dubizzle_domain::market::Listed;
use dubizzle_domain::search::Search;
use futures_util::{StreamExt, stream};
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::site::{Site, SiteError};

// a market reads this many pages of a search at most: its newest 2,000 listings
const PAGES: u32 = 8;

// so many of the cheapest listings' pages are on their way at once. How many reach the site is the site's to say
const AT_ONCE: usize = 6;

// a market is one finding on its order, reserved under the counterparty's name alone, so a restart never posts a second
const MARKET: &str = "dubizzle";

// tells a market order what everything its searches list is offered for: reads all they list, opens the cheapest
// listings' own pages, and hands the order the market, once
pub struct TellMarket<'a> {
    site: &'a dyn Site,
}

impl<'a> TellMarket<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(
        &self,
        order: OrderId,
        searches: &[Search],
        not_checked: &[String],
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        if courier.holds(MARKET) {
            return Ok(Again::Never);
        }

        let mut listed = Listed::new();

        for search in searches {
            let mut read = Vec::new();
            let mut lists = 0;
            let mut all_read = false;

            for page in 1..=PAGES {
                let found = self
                    .site
                    .all_listed(search, page)
                    .await
                    .map_err(|error| LookError::new(&error.to_string()))?;

                read.extend_from_slice(found.listings());
                lists = found.lists();

                if found.is_last() {
                    all_read = true;
                    break;
                }
            }

            listed.add(search.section(), &read, lists, all_read);
        }

        let opened = stream::iter(listed.cheapest())
            .map(async |(section, listing)| {
                let page = self.site.listing(section, &listing).await;

                (listing, page)
            })
            .buffer_unordered(AT_ONCE)
            .collect::<Vec<_>>()
            .await;

        let mut pages = BTreeMap::new();
        let mut missed = 0;

        for (listing, page) in opened {
            match page {
                Ok(page) => {
                    pages.insert(listing.id().clone(), page);
                }
                // a page that no longer reads won't at the next look either: its line shows what the search does
                Err(error @ SiteError::Changed { .. }) => {
                    warn!(%error, %order, listing = listing.url(), "the listing's page is passed over")
                }
                Err(error @ SiteError::Unread { .. }) => {
                    warn!(%error, %order, listing = listing.url(), "the listing's page can't be read");
                    missed += 1;
                }
            }
        }

        // the cheapest are where the reasons for a price are, so a market isn't told without them
        if missed > 0 {
            return Err(LookError::new(&format!(
                "pages of the cheapest listings missed: {missed}"
            )));
        }

        let market = listed.market(searches, not_checked, &pages, OffsetDateTime::now_utc());

        match courier.deliver(MARKET, &Parcel::market(&market)).await? {
            courier::Delivered::Sent(slot) => {
                info!(%order, %slot, listings = market.read(), "the market is told")
            }
            courier::Delivered::Held => {}
        }

        Ok(Again::Never)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use counterparty::taking::testing::FakeBroker;
    use dubizzle_domain::listing::{ListingId, ListingPage};
    use dubizzle_domain::search::Section;

    use super::*;
    use crate::site::Found;
    use crate::testing::{FakeSite, listing, order_id};

    #[tokio::test]
    async fn a_market_reads_every_page_opens_the_cheapest_and_is_told_once() {
        let broker = FakeBroker::new();
        let site = FakeSite::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let sofas = [Search::new(Section::Classifieds, "corner sofa", None, None)];

        site.listed.lock().await.extend([
            Found::new(vec![listing("103", 900), listing("102", 300)], false).with_lists(3),
            Found::new(vec![listing("101", 500)], true).with_lists(3),
        ]);
        // the one at 500 is gone by the time its page is read
        let worn = ListingPage::new(
            listing("102", 300),
            "Worn arms",
            BTreeMap::new(),
            Vec::new(),
        );
        let dear = ListingPage::new(listing("103", 900), "", BTreeMap::new(), Vec::new());
        site.pages_of_listings
            .lock()
            .await
            .extend([(ListingId::new("102"), worn), (ListingId::new("103"), dear)]);

        let first = TellMarket::new(&site).run(order_id(1), &sofas, &[], &courier).await;
        let again = TellMarket::new(&site).run(order_id(1), &sofas, &[], &courier).await;

        let readies = broker.readies.lock().await;
        let uploads = broker.uploads.lock().await;
        let text = uploads
            .iter()
            .find(|(_, _, file)| file.name() == "market.txt")
            .map(|(_, _, file)| String::from_utf8_lossy(file.bytes()).into_owned());

        assert!(matches!(first, Ok(Again::Never)));
        assert!(matches!(again, Ok(Again::Never)));
        assert_eq!(*site.searched.lock().await, [1, 2]);
        assert_eq!(readies.len(), 1);
        assert_eq!(
            readies[0].2.title(),
            "Market: \"corner sofa\" in Classifieds, anywhere in the UAE, 2 listings"
        );
        assert_eq!(
            text.as_deref().and_then(|text| text.split_once("\n\n")).map(|(_, lines)| lines),
            Some(
                "AED 300 · 1 · Grey corner sofa · Worn arms\n\
                 AED 900 · 2 · Grey corner sofa\n"
            )
        );
    }
}
