#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use counterparty::taking::broker::{Budget, Order, OrderId};
use time::macros::datetime;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, Catalogue, CitySlug, Make, MakeSlug, ModelSlug};
use used_cars_domain::market::Market;
use used_cars_domain::query::{Alternative, Bounds, CarQuery, ModelChoice};
use used_cars_domain::reading::Reading;
use uuid::Uuid;

use crate::ad_page::{AdPage, offer_sheet};
use crate::reader::{OrderReader, ReaderError};
use crate::site::{AdPages, SiteError};

pub fn market() -> Market {
    Market::new("CarSwitch", "carswitch.com", "condition")
}

pub fn order_id(id: u128) -> OrderId {
    OrderId::new(Uuid::from_u128(id))
}

pub fn order(id: u128, budget: &str) -> Order {
    Order::new(
        order_id(id),
        "{\"want\":\"a Camry\"}",
        Some(Budget::new(budget, "AED")),
        datetime!(2026-12-11 18:00 +04:00),
        datetime!(2026-12-13 18:00 +04:00),
    )
}

pub fn ad(listing: u32, price: i64) -> Ad {
    let car = Car::new(
        MakeSlug::new("toyota").unwrap(),
        ModelSlug::new("camry").unwrap(),
        Year::new(2020),
        Some(Transmission::Automatic),
        Some(BodySlug::new("suv").unwrap()),
    );

    Ad::new(
        ListingId::new(&listing.to_string()),
        &format!("https://carswitch.com/dubai/used-car/toyota/camry/2020/{listing}"),
        Some(CitySlug::new("dubai").unwrap()),
        car,
        Kilometres::new(84000),
        Aed::new(price),
    )
}

pub fn page(ad: Ad) -> AdPage {
    let offer = offer_sheet(&ad, datetime!(2026-12-13 09:00 +04:00));

    AdPage::new(ad, "Toyota Camry 2020", "{\"car\":{}}".to_owned(), offer)
        .with_schema("{\"@type\":\"Car\"}".to_owned())
}

pub fn camry(cap: i64) -> CarQuery {
    CarQuery::new(vec![alternative(cap)])
}

pub fn alternative(cap: i64) -> Alternative {
    Alternative::new(
        vec![CitySlug::new("dubai").unwrap()],
        vec![ModelChoice::new(
            MakeSlug::new("toyota").unwrap(),
            Some(ModelSlug::new("camry").unwrap()),
        )],
        Vec::new(),
        Bounds::new(None, None),
        Bounds::new(None, None),
        Bounds::new(None, Some(Aed::new(cap))),
        None,
    )
}

pub fn catalogue() -> Catalogue {
    let cities = BTreeMap::from([
        (CitySlug::new("dubai").unwrap(), "Dubai".to_owned()),
        (CitySlug::new("abudhabi").unwrap(), "Abu Dhabi".to_owned()),
    ]);
    let makes = BTreeMap::from([(
        MakeSlug::new("toyota").unwrap(),
        Make::new(
            "Toyota".to_owned(),
            BTreeMap::from([
                (ModelSlug::new("camry").unwrap(), "Camry".to_owned()),
                (ModelSlug::new("supra").unwrap(), "Supra".to_owned()),
            ]),
        ),
    )]);
    let bodies = BTreeMap::from([(BodySlug::new("suv").unwrap(), "SUV".to_owned())]);

    Catalogue::new(market(), cities, makes, bodies)
}

#[derive(Default)]
pub struct FakePages {
    pub pages: Mutex<BTreeMap<ListingId, AdPage>>,
}

impl FakePages {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&self, page: AdPage) {
        self.pages.lock().unwrap().insert(page.ad().listing().clone(), page);
    }
}

#[async_trait]
impl AdPages for FakePages {
    fn market(&self) -> Market {
        market()
    }

    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError> {
        Ok(self.pages.lock().unwrap().get(ad.listing()).cloned())
    }
}

#[derive(Default)]
pub struct CountingReader {
    pub reads: Mutex<usize>,
}

#[async_trait]
impl OrderReader for CountingReader {
    async fn read(&self, _order: &Order, _catalogue: &Catalogue) -> Result<Reading, ReaderError> {
        *self.reads.lock().unwrap() += 1;

        Ok(Reading::search(
            vec![alternative(55000)],
            vec!["ceramic coating".to_owned()],
        ))
    }
}
