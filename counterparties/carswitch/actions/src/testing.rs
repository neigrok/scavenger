use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use async_trait::async_trait;
use carswitch_domain::listing::Listing;
use carswitch_domain::market::MARKET;
use used_cars_actions::ad_page::AdPage;
use used_cars_actions::site::{AdPages, SiteError};
use used_cars_actions::testing;
use used_cars_domain::ad::{Ad, ListingId};
use used_cars_domain::catalogue::{BodySlug, Catalogue};
use used_cars_domain::market::Market;

use crate::site::Site;

#[derive(Default)]
pub struct FakeSite {
    pub catalogue: Mutex<Option<Catalogue>>,
    pub search: Mutex<Option<Listing>>,
    pub latest: Mutex<Vec<Listing>>,
    pub bodies: Mutex<BTreeMap<BodySlug, Vec<Listing>>>,
    pub found: Mutex<BTreeMap<ListingId, Option<Ad>>>,
    // ads whose search page doesn't parse
    pub unreadable: Mutex<BTreeSet<ListingId>>,
    pub pages: Mutex<BTreeMap<ListingId, AdPage>>,
}

impl FakeSite {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Site for FakeSite {
    async fn catalogue(&self) -> Result<Catalogue, SiteError> {
        Ok(self.catalogue.lock().unwrap().clone().unwrap_or_else(testing::catalogue))
    }

    async fn search(&self) -> Result<Listing, SiteError> {
        Ok(self
            .search
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Listing::new(Vec::new(), None, Some(0))))
    }

    async fn latest(&self, page: u16) -> Result<Listing, SiteError> {
        Ok(self
            .latest
            .lock()
            .unwrap()
            .get(usize::from(page - 1))
            .cloned()
            .unwrap_or_else(|| Listing::new(Vec::new(), None, None)))
    }

    async fn body(&self, body: &BodySlug, page: u16) -> Result<Listing, SiteError> {
        Ok(self
            .bodies
            .lock()
            .unwrap()
            .get(body)
            .and_then(|pages| pages.get(usize::from(page - 1)))
            .cloned()
            .unwrap_or_else(|| Listing::new(Vec::new(), None, None)))
    }

    async fn find(&self, listing: &ListingId) -> Result<Option<Ad>, SiteError> {
        if self.unreadable.lock().unwrap().contains(listing) {
            return Err(SiteError::Changed {
                site: MARKET.domain(),
                reason: "a list of ads".to_owned(),
            });
        }

        Ok(self.found.lock().unwrap().get(listing).cloned().flatten())
    }
}

#[async_trait]
impl AdPages for FakeSite {
    fn market(&self) -> Market {
        MARKET
    }

    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError> {
        Ok(self.pages.lock().unwrap().get(ad.listing()).cloned())
    }
}
