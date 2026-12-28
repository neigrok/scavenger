use std::collections::BTreeMap;

use amazon_domain::price::Aed;
use amazon_domain::product::{Asin, Product, ProductPage};
use amazon_domain::reading::OrderReading;
use amazon_domain::search::Search;
use async_trait::async_trait;
use counterparty::taking::broker::{Budget, Order, OrderId};
use counterparty::taking::photos::{Photo, PhotoSource, PhotoUnread};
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
        r#"{"want":"a floor lamp"}"#,
        budget,
        datetime!(2026-12-16 10:00 UTC),
        datetime!(2026-12-23 10:00 UTC),
    )
}

pub fn lamp(asin: &str, dirhams: u64) -> Product {
    Product::new(Asin::new(asin), "Big lamp", Aed::new(dirhams, 0))
}

// amazon.ae in memory: what any search lists now, and the pages of the products on offer
#[derive(Default)]
pub struct FakeSite {
    pub listed: Mutex<Vec<Product>>,
    pub pages: Mutex<BTreeMap<Asin, ProductPage>>,
    pub opened: Mutex<u32>,
}

impl FakeSite {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn plain_page(dirhams: u64) -> ProductPage {
        ProductPage::new(
            "Big lamp",
            Aed::new(dirhams, 0),
            "A lamp.",
            BTreeMap::new(),
            Vec::new(),
        )
    }

    // what every search lists from now on, each product with a plain page at the same price
    pub async fn list<const N: usize>(&self, products: [Product; N]) {
        for product in &products {
            let page = ProductPage::new(
                product.title(),
                product.price(),
                "A lamp.",
                BTreeMap::new(),
                Vec::new(),
            );

            self.show(product.asin(), page).await;
        }

        *self.listed.lock().await = products.to_vec();
    }

    pub async fn show(&self, asin: &Asin, page: ProductPage) {
        self.pages.lock().await.insert(asin.clone(), page);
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

    async fn product(&self, asin: &Asin) -> Result<Option<ProductPage>, SiteError> {
        *self.opened.lock().await += 1;

        Ok(self.pages.lock().await.get(asin).cloned())
    }
}

#[async_trait]
impl PhotoSource for FakeSite {
    // every photo reads but one that is gone
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        if url.ends_with("gone.jpg") {
            return Err(PhotoUnread::new(&format!("{url} answered with 404")));
        }

        Ok(Photo::new("image/jpeg", url.as_bytes().to_vec()))
    }
}

// reads every order as a search for floor lamps
pub struct ScriptedReader {
    pub reads: Mutex<u32>,
}

impl ScriptedReader {
    pub fn lamps() -> Self {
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
            searches: vec![Search::new("floor lamp", None)],
            caveats: Vec::new(),
        })
    }
}
