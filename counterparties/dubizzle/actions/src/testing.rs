use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use counterparty::taking::broker::{Budget, Order, OrderId};
use counterparty::taking::photos::{Photo, PhotoSource, PhotoUnread};
use dubizzle_domain::listing::{Aed, Listing, ListingId, ListingPage};
use dubizzle_domain::reading::OrderReading;
use dubizzle_domain::search::{Emirate, Search, Section};
use time::macros::datetime;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::reader::{OrderReader, ReaderError};
use crate::site::{Found, Site, SiteError};

pub fn order_id(id: u128) -> OrderId {
    OrderId::new(Uuid::from_u128(id))
}

pub fn order(id: u128, budget: &str) -> Order {
    Order::new(
        order_id(id),
        r#"{"want":"a Toyota Corolla"}"#,
        Some(Budget::new(budget, "AED")),
        datetime!(2026-12-13 10:00 UTC),
        datetime!(2026-12-20 10:00 UTC),
    )
}

pub fn listing(id: &str, price: u64) -> Listing {
    Listing::new(
        ListingId::new(id),
        "Grey corner sofa",
        Some(Aed::new(price)),
        &format!("https://uae.dubizzle.com/classified/{id}"),
    )
}

// dubizzle.com in memory: one search's pages in turn, the same listed for a market, and the listings' own pages
#[derive(Default)]
pub struct FakeSite {
    pub pages: Mutex<Vec<Found>>,
    pub listed: Mutex<Vec<Found>>,
    pub searched: Mutex<Vec<u32>>,
    pub pages_of_listings: Mutex<BTreeMap<ListingId, ListingPage>>,
    pub a_page_takes: Duration,
    pub opened: Mutex<u32>,
    pub fetched: Mutex<Vec<String>>,
}

impl FakeSite {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Site for FakeSite {
    async fn search(&self, _search: &Search, page: u32) -> Result<Found, SiteError> {
        self.searched.lock().await.push(page);

        let pages = self.pages.lock().await;
        let index = usize::try_from(page).unwrap_or(usize::MAX) - 1;

        Ok(pages.get(index).cloned().unwrap_or_else(|| Found::new(Vec::new(), true)))
    }

    async fn all_listed(&self, _search: &Search, page: u32) -> Result<Found, SiteError> {
        self.searched.lock().await.push(page);

        let listed = self.listed.lock().await;
        let index = usize::try_from(page).unwrap_or(usize::MAX) - 1;

        Ok(listed.get(index).cloned().unwrap_or_else(|| Found::new(Vec::new(), true)))
    }

    async fn listing(
        &self,
        _section: Section,
        listing: &Listing,
    ) -> Result<Option<ListingPage>, SiteError> {
        *self.opened.lock().await += 1;
        tokio::time::sleep(self.a_page_takes).await;

        Ok(self.pages_of_listings.lock().await.get(listing.id()).cloned())
    }
}

#[async_trait]
impl PhotoSource for FakeSite {
    // every photo reads but one that is gone
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        if url.ends_with("gone.jpg") {
            return Err(PhotoUnread::new(&format!("{url} answered with 404")));
        }

        self.fetched.lock().await.push(url.to_owned());

        Ok(Photo::new("image/jpeg", url.as_bytes().to_vec()))
    }
}

// reads every order as a Toyota Corolla in Dubai
pub struct ScriptedReader {
    pub reads: Mutex<u32>,
}

impl ScriptedReader {
    pub fn corollas() -> Self {
        Self {
            reads: Mutex::new(0),
        }
    }
}

#[async_trait]
impl OrderReader for ScriptedReader {
    async fn read(&self, _order: &Order) -> Result<OrderReading, ReaderError> {
        *self.reads.lock().await += 1;

        Ok(OrderReading::Search {
            searches: vec![Search::new(
                Section::Motors,
                "toyota corolla",
                None,
                Some(Emirate::Dubai),
            )],
            caveats: Vec::new(),
        })
    }
}
