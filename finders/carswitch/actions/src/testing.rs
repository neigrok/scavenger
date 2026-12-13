use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use carswitch_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission, Year};
use carswitch_domain::answer::Answer;
use carswitch_domain::catalogue::{BodySlug, Catalogue, CitySlug, Make, MakeSlug, ModelSlug};
use carswitch_domain::delivery::AdPage;
use carswitch_domain::index::Listing;
use carswitch_domain::query::{Alternative, Bounds, CarQuery, ModelChoice};
use carswitch_domain::reading::Reading;
use finder::broker::{Budget, Order, OrderId};
use time::macros::datetime;
use uuid::Uuid;

use crate::answers::{Answers, AnswersError};
use crate::reader::{OrderReader, ReaderError};
use crate::site::{Site, SiteError};

pub fn order_id(id: u128) -> OrderId {
    OrderId::new(Uuid::from_u128(id))
}

pub fn order(id: u128, budget: &str) -> Order {
    Order::new(
        order_id(id),
        "{\"want\":\"a Camry\"}",
        Some(Budget::new(budget, "AED")),
        datetime!(2026-12-13 18:00 +04:00),
    )
}

pub fn ad(listing: u64, price: i64) -> Ad {
    let car = Car::new(
        MakeSlug::new("toyota").unwrap(),
        ModelSlug::new("camry").unwrap(),
        Year::new(2020),
        Some(Transmission::Automatic),
        Some(BodySlug::new("suv").unwrap()),
    );

    Ad::new(
        ListingId::new(listing),
        CitySlug::new("dubai").unwrap(),
        car,
        Kilometres::new(84000),
        Aed::new(price),
    )
}

pub fn page(ad: Ad) -> AdPage {
    AdPage::new(
        ad.clone(),
        format!(
            "https://carswitch.com/{}/used-car/{}/{}/{}/{}",
            ad.city(),
            ad.make(),
            ad.model(),
            ad.year(),
            ad.listing()
        ),
        "Toyota Camry 2020".to_owned(),
        "{\"@type\":\"Car\"}".to_owned(),
        "{\"car\":{}}".to_owned(),
    )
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

    Catalogue::new(cities, makes, bodies)
}

#[derive(Default)]
pub struct FakeSite {
    pub catalogue: Mutex<Option<Catalogue>>,
    pub search: Mutex<Option<Listing>>,
    pub latest: Mutex<Vec<Listing>>,
    pub bodies: Mutex<BTreeMap<BodySlug, Vec<Listing>>>,
    pub found: Mutex<BTreeMap<ListingId, Option<Ad>>>,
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
        Ok(self.catalogue.lock().unwrap().clone().unwrap_or_else(catalogue))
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

    async fn find(&self, listing: ListingId) -> Result<Option<Ad>, SiteError> {
        Ok(self.found.lock().unwrap().get(&listing).cloned().flatten())
    }

    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError> {
        Ok(self.pages.lock().unwrap().get(&ad.listing()).cloned())
    }
}

pub struct CountingReader {
    pub reads: Mutex<usize>,
}

impl CountingReader {
    pub fn new() -> Self {
        Self {
            reads: Mutex::new(0),
        }
    }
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

#[derive(Default)]
pub struct FakeAnswers {
    pub kept: Mutex<BTreeMap<OrderId, Answer>>,
}

impl FakeAnswers {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Answers for FakeAnswers {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer>, AnswersError> {
        Ok(self.kept.lock().unwrap().get(&order).cloned())
    }

    async fn keep(&self, order: OrderId, answer: &Answer) -> Result<(), AnswersError> {
        self.kept.lock().unwrap().insert(order, answer.clone());

        Ok(())
    }
}
