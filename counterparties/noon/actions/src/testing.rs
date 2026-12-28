use std::collections::BTreeMap;

use async_trait::async_trait;
use counterparty::taking::broker::{Budget, Order, OrderId};
use counterparty::taking::photos::{Photo, PhotoSource, PhotoUnread};
use noon_domain::price::Aed;
use noon_domain::product::{Offer, OfferCode, Product, ProductPage, Sku};
use noon_domain::reading::OrderReading;
use noon_domain::search::Search;
use time::macros::datetime;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::reader::{OrderReader, ReaderError};
use crate::site::{Site, SiteError};

pub fn order_id(id: u128) -> OrderId {
    OrderId::new(Uuid::from_u128(id))
}

pub fn order(id: u128, budget: Option<Budget>) -> Order {
    Order::new(
        order_id(id),
        r#"{"want":"an office chair"}"#,
        budget,
        datetime!(2026-12-16 10:00 UTC),
        datetime!(2026-12-23 10:00 UTC),
    )
}

pub fn chair(sku: &str, dirhams: u64) -> Product {
    Product::new(
        Sku::new(sku),
        OfferCode::new("offer-1"),
        "office-chair-fits",
        "Big chair",
        Aed::new(dirhams, 0),
    )
}

// noon.com in memory: what any search lists now, and the pages of the products on offer
#[derive(Default)]
pub struct FakeSite {
    pub listed: Mutex<Vec<Product>>,
    pub pages: Mutex<BTreeMap<Sku, ProductPage>>,
    pub opened: Mutex<u32>,
}

impl FakeSite {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn plain_page(dirhams: u64) -> ProductPage {
        ProductPage::new(
            "Big chair",
            "A chair.",
            BTreeMap::new(),
            Vec::new(),
            vec![Offer::new(
                OfferCode::new("offer-1"),
                "",
                Aed::new(dirhams, 0),
                BTreeMap::new(),
            )],
        )
    }

    // what every search lists from now on, each product with a plain page at the same price
    pub async fn list<const N: usize>(&self, products: [Product; N]) {
        for product in &products {
            let page = ProductPage::new(
                product.title(),
                "A chair.",
                BTreeMap::new(),
                Vec::new(),
                vec![Offer::new(
                    product.offer().clone(),
                    "",
                    product.price(),
                    BTreeMap::new(),
                )],
            );

            self.show(product.sku(), page).await;
        }

        *self.listed.lock().await = products.to_vec();
    }

    pub async fn show(&self, sku: &Sku, page: ProductPage) {
        self.pages.lock().await.insert(sku.clone(), page);
    }
}

#[async_trait]
impl Site for FakeSite {
    // every search is answered but one for something blocked
    async fn search(&self, search: &Search) -> Result<Vec<Product>, SiteError> {
        if search.words().starts_with("blocked") {
            return Err(SiteError::Unread {
                reason: "a challenge".to_owned(),
            });
        }

        Ok(self.listed.lock().await.clone())
    }

    async fn product(&self, sku: &Sku) -> Result<Option<ProductPage>, SiteError> {
        *self.opened.lock().await += 1;

        Ok(self.pages.lock().await.get(sku).cloned())
    }
}

#[async_trait]
impl PhotoSource for FakeSite {
    // every photo reads but one that is gone
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        if url.ends_with("gone.avif") {
            return Err(PhotoUnread::new(&format!("{url} answered with 404")));
        }

        Ok(Photo::new("image/jpeg", url.as_bytes().to_vec()))
    }
}

// reads every order as a search for office chairs
pub struct ScriptedReader {
    pub reads: Mutex<u32>,
}

impl ScriptedReader {
    pub fn chairs() -> Self {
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
            searches: vec![Search::new("office chair", None)],
            caveats: Vec::new(),
        })
    }
}
