pub mod pages;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use dubizzle_actions::site::{Found, Photo, Site as Port, SiteError as PortError};
use dubizzle_domain::listing::{Listing, ListingPage};
use dubizzle_domain::search::{Search, Section};
use web::Mismatch;
use web::client::{Api, Client, ClientError, Files, Request, Response};
use web::limiter::Limiter;

pub const SITE: &str = "https://uae.dubizzle.com";

pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

// pages the counterparty asks for, the most pressing last. A search is one page and all a new order has to go by, so it goes
// before what other orders have still to read
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Listing,
    Search,
}

// photos come from the image host, which no page waits for and which needs no pause between them
const PHOTOS_AT_ONCE: usize = 8;

// the pace holds for the whole counterparty: every order it looks for shares the one site
#[derive(Clone, Debug)]
pub struct Config {
    pub timeout: Duration,
    pub at_once: usize,
    pub interval: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            at_once: 4,
            interval: Duration::from_millis(250),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SiteError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(transparent)]
    Parsed(#[from] Mismatch),
    #[error("{url} answered with {code}")]
    Answered { url: String, code: u16 },
}

impl From<SiteError> for PortError {
    fn from(error: SiteError) -> Self {
        match error {
            SiteError::Parsed(mismatch) => PortError::Changed {
                reason: mismatch.to_string(),
            },
            other @ (SiteError::Client(_) | SiteError::Answered { .. }) => PortError::Unread {
                reason: other.to_string(),
            },
        }
    }
}

pub struct DubizzleSite {
    limiter: Limiter<Priority>,
    photo_limiter: Limiter<()>,
    api: Arc<dyn Api>,
    files: Arc<dyn Files>,
}

impl DubizzleSite {
    pub fn new(config: Config) -> Self {
        let client = Arc::new(Client::new(config.timeout));

        Self::with_ports(config, client.clone(), client)
    }

    pub fn with_ports(config: Config, api: Arc<dyn Api>, files: Arc<dyn Files>) -> Self {
        Self {
            limiter: Limiter::new(config.at_once, config.interval),
            photo_limiter: Limiter::new(PHOTOS_AT_ONCE, Duration::ZERO),
            api,
            files,
        }
    }

    pub async fn search(&self, search: &Search, page: u32) -> Result<Found, SiteError> {
        let request = pages::search::request(search, page);
        let url = request.url().to_owned();
        let response = self.send(request, Priority::Search).await?;

        if response.status() != 200 {
            return Err(SiteError::Answered {
                url,
                code: response.status(),
            });
        }

        Ok(pages::search::read(
            search.section(),
            &response,
            &url,
            page,
        )?)
    }

    pub async fn all_listed(&self, search: &Search, page: u32) -> Result<Found, SiteError> {
        let request = pages::search::all_listed_request(search, page);
        let url = request.url().to_owned();
        let response = self.send(request, Priority::Search).await?;

        if response.status() != 200 {
            return Err(SiteError::Answered {
                url,
                code: response.status(),
            });
        }

        Ok(pages::search::read(
            search.section(),
            &response,
            &url,
            page,
        )?)
    }

    pub async fn listing(
        &self,
        section: Section,
        listing: &Listing,
    ) -> Result<Option<ListingPage>, SiteError> {
        let request = pages::listing::request(section, listing);
        let url = request.url().to_owned();
        let response = self.send(request, Priority::Listing).await?;

        match response.status() {
            200 => Ok(pages::listing::read(section, listing, &response, &url)?),
            404 | 410 => Ok(None),
            code => Err(SiteError::Answered { url, code }),
        }
    }

    pub async fn photo(&self, url: &str) -> Result<Photo, SiteError> {
        let _turn = self.photo_limiter.turn(()).await;
        let image = self.files.fetch(url).await?;

        Ok(Photo::new(image.media_type(), image.bytes().to_vec()))
    }

    async fn send(&self, request: Request, priority: Priority) -> Result<Response, SiteError> {
        let _turn = self.limiter.turn(priority).await;

        Ok(self.api.send(request).await?)
    }
}

#[async_trait]
impl Port for DubizzleSite {
    async fn search(&self, search: &Search, page: u32) -> Result<Found, PortError> {
        Ok(DubizzleSite::search(self, search, page).await?)
    }

    async fn all_listed(&self, search: &Search, page: u32) -> Result<Found, PortError> {
        Ok(DubizzleSite::all_listed(self, search, page).await?)
    }

    async fn listing(
        &self,
        section: Section,
        listing: &Listing,
    ) -> Result<Option<ListingPage>, PortError> {
        Ok(DubizzleSite::listing(self, section, listing).await?)
    }

    async fn photo(&self, url: &str) -> Result<Photo, PortError> {
        Ok(DubizzleSite::photo(self, url).await?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use dubizzle_domain::car::{
        Body, Bounds, CarFilters, Choices, Fuel, Seller, Specs, Transmission,
    };
    use dubizzle_domain::listing::{Aed, ListingId};
    use dubizzle_domain::search::Emirate;
    use futures_util::future::join_all;
    use serde_json::{Value, json};
    use tokio::sync::Mutex;

    use super::*;
    use web::client::Image;

    fn config() -> Config {
        Config {
            interval: Duration::from_millis(1),
            ..Config::default()
        }
    }

    fn response(body: Value) -> Response {
        Response::new(200, "application/json", body.to_string().into_bytes())
    }

    fn search_page() -> Response {
        response(json!({
            "hits": [{
                "uuid": "101",
                "name": {"en": "Grey corner sofa"},
                "price": 900,
                "absolute_url": {"en": "https://dubai.dubizzle.com/classified/101/"}
            }],
            "nbPages": 1,
            "page": 0
        }))
    }

    fn sofas() -> Search {
        Search::new(Section::Classifieds, "corner sofa", None, None)
    }

    struct FakeApi {
        answers: Mutex<VecDeque<Response>>,
        requests: Mutex<Vec<Request>>,
    }

    impl FakeApi {
        fn new(answers: Vec<Response>) -> Self {
            Self {
                answers: Mutex::new(answers.into()),
                requests: Mutex::new(Vec::new()),
            }
        }

        async fn requests(&self) -> Vec<Request> {
            self.requests.lock().await.clone()
        }
    }

    #[async_trait]
    impl Api for FakeApi {
        async fn send(&self, request: Request) -> Result<Response, ClientError> {
            self.requests.lock().await.push(request);

            Ok(self
                .answers
                .lock()
                .await
                .pop_front()
                .unwrap_or_else(|| Response::new(500, "application/json", Vec::new())))
        }
    }

    // takes its time, and says how many it was answering when each request came
    #[derive(Default)]
    struct BusyApi {
        answering: AtomicUsize,
        seen: Mutex<Vec<usize>>,
    }

    #[async_trait]
    impl Api for BusyApi {
        async fn send(&self, _request: Request) -> Result<Response, ClientError> {
            let others = self.answering.fetch_add(1, Ordering::Relaxed);
            self.seen.lock().await.push(others);

            tokio::time::sleep(Duration::from_secs(1)).await;
            self.answering.fetch_sub(1, Ordering::Relaxed);

            Ok(Response::new(404, "application/json", Vec::new()))
        }
    }

    struct FakeFiles {
        urls: Mutex<Vec<String>>,
    }

    impl FakeFiles {
        fn new() -> Self {
            Self {
                urls: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl Files for FakeFiles {
        async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
            self.urls.lock().await.push(url.to_owned());

            Ok(Image::new("image/jpeg", b"photo".to_vec()))
        }
    }

    #[tokio::test]
    async fn a_search_asks_algolia_and_reads_what_it_lists() {
        let api = Arc::new(FakeApi::new(vec![search_page()]));
        let site = DubizzleSite::with_ports(config(), api.clone(), Arc::new(FakeFiles::new()));

        let found = site.search(&sofas(), 1).await.unwrap();
        let requests = api.requests().await;

        assert_eq!(found.listings()[0].title(), "Grey corner sofa");
        assert_eq!(found.listings()[0].price(), Some(Aed::new(900)));
        assert!(found.is_last());
        assert_eq!(
            requests[0].url(),
            "https://WD0PTZ13ZS-dsn.algolia.net/1/indexes/by_added_desc_classified.com/query"
        );
    }

    #[tokio::test]
    async fn a_listing_dubizzle_has_no_page_for_is_gone_at_once() {
        let api = Arc::new(FakeApi::new(vec![Response::new(
            404,
            "application/json",
            b"{\"detail\":\"No Listing matches the given query.\"}".to_vec(),
        )]));
        let site = DubizzleSite::with_ports(config(), api.clone(), Arc::new(FakeFiles::new()));
        let sofa = Listing::new(
            ListingId::new("101"),
            "Grey corner sofa",
            Some(Aed::new(900)),
            "https://uae.dubizzle.com/classified/101/",
        );

        let page = site.listing(Section::Classifieds, &sofa).await.unwrap();

        assert_eq!(page, None);
        assert_eq!(api.requests().await.len(), 1);
    }

    #[tokio::test]
    async fn an_answer_other_than_a_page_is_unread_and_names_who_gave_it() {
        let api = Arc::new(FakeApi::new(vec![Response::new(
            503,
            "application/json",
            Vec::new(),
        )]));
        let site = DubizzleSite::with_ports(config(), api, Arc::new(FakeFiles::new()));

        let error = PortError::from(site.search(&sofas(), 1).await.unwrap_err());

        assert_eq!(
            error,
            PortError::Unread {
                reason: "https://WD0PTZ13ZS-dsn.algolia.net/1/indexes/by_added_desc_classified.com/query \
                         answered with 503"
                    .to_owned(),
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn two_orders_looked_for_at_once_ask_for_no_more_pages_at_once_than_one() {
        let api = Arc::new(BusyApi::default());
        let site = DubizzleSite::with_ports(
            Config {
                at_once: 2,
                ..config()
            },
            api.clone(),
            Arc::new(FakeFiles::new()),
        );
        let sofa = Listing::new(
            ListingId::new("101"),
            "Grey corner sofa",
            Some(Aed::new(900)),
            "https://uae.dubizzle.com/classified/101/",
        );
        let order = async || {
            join_all((0..3).map(|_| site.listing(Section::Classifieds, &sofa))).await;
        };

        tokio::join!(order(), order());

        assert_eq!(*api.seen.lock().await, [0, 1, 1, 1, 1, 1]);
    }

    #[tokio::test]
    async fn a_photo_comes_through_the_files_port() {
        let files = Arc::new(FakeFiles::new());
        let site =
            DubizzleSite::with_ports(config(), Arc::new(FakeApi::new(Vec::new())), files.clone());

        let photo = site.photo("https://dbz-images.dubizzle.com/1.jpg").await.unwrap();

        assert_eq!(photo, Photo::new("image/jpeg", b"photo".to_vec()));
        assert_eq!(
            *files.urls.lock().await,
            ["https://dbz-images.dubizzle.com/1.jpg"]
        );
    }

    #[tokio::test]
    #[ignore = "reads dubizzle.com's apis"]
    async fn the_live_site_lists_a_markets_page_with_its_particulars_in_every_section() {
        let site = DubizzleSite::new(Config::default());
        let searches = [
            Search::new(Section::Motors, "nissan patrol", None, None),
            Search::new(Section::RentalCars, "toyota", None, None),
            Search::new(
                Section::PropertyForRent,
                "studio",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::PropertyForSale,
                "apartment",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(Section::Classifieds, "corner sofa", None, None),
        ];

        for search in &searches {
            let found = site.all_listed(search, 1).await.unwrap();
            let with_particulars =
                found.listings().iter().filter(|listing| !listing.particulars().is_empty()).count();

            assert_eq!(
                found.listings().len(),
                found.lists().min(250),
                "{}",
                search.describe()
            );
            assert!(
                with_particulars * 10 > found.listings().len() * 9,
                "{}: {with_particulars}",
                search.describe()
            );
        }
    }

    #[tokio::test]
    #[ignore = "reads dubizzle.com's apis"]
    async fn the_live_site_reads_a_search_and_its_newest_listing_in_every_section() {
        let site = DubizzleSite::new(Config::default());
        let searches = [
            Search::new(
                Section::Motors,
                "toyota corolla",
                Some(Aed::new(60000)),
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::RentalCars,
                "toyota corolla",
                Some(Aed::new(5000)),
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::PropertyForRent,
                "studio",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::PropertyForSale,
                "apartment",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::Classifieds,
                "corner sofa",
                None,
                Some(Emirate::Dubai),
            ),
        ];

        let mut photos = Vec::new();

        let small_suvs = Search::new(
            Section::Motors,
            "",
            Some(Aed::new(60000)),
            Some(Emirate::Dubai),
        )
        .with_car(CarFilters::any().with_bodies(Choices::new(&[Body::Crossover, Body::Suv])));
        let of_a_class = site.search(&small_suvs, 1).await.unwrap();

        assert_eq!(of_a_class.listings().len(), 100);
        assert!(of_a_class.listings().iter().all(|listing| small_suvs.admits(listing)));

        // each filter by itself, as one Dubizzle no longer knows finds nothing
        let any = CarFilters::any;
        let held_to = [
            (
                any().with_years(Bounds::new(Some(2020), Some(2022)).unwrap()),
                "Year",
                vec!["2020", "2021", "2022"],
            ),
            (
                any().with_specs(Choices::new(&[Specs::American])),
                "Regional Specs",
                vec!["American Specs"],
            ),
            (
                any().with_transmissions(Choices::new(&[Transmission::Manual])),
                "Transmission Type",
                vec!["Manual Transmission"],
            ),
            (
                any().with_fuels(Choices::new(&[Fuel::Diesel])),
                "Fuel Type",
                vec!["Diesel"],
            ),
            (
                any().with_sellers(Choices::new(&[Seller::Owner])),
                "Seller type",
                vec!["Owner"],
            ),
        ];
        for (car, detail, allowed) in held_to {
            let search = Search::new(Section::Motors, "toyota", None, None).with_car(car);
            let found = site.search(&search, 1).await.unwrap();
            let newest = found.listings().first().expect("a listing");
            let page = site.listing(Section::Motors, newest).await.unwrap().expect("its page");
            let listed = page.details().get(detail).map(String::as_str).unwrap_or_default();

            assert!(allowed.contains(&listed), "{}: {listed}", search.describe());
        }

        let little_driven = Search::new(Section::Motors, "toyota", None, None)
            .with_car(any().with_kilometres(Bounds::new(Some(1000), Some(50000)).unwrap()));
        let found = site.search(&little_driven, 1).await.unwrap();
        let newest = found.listings().first().expect("a listing");
        let page = site.listing(Section::Motors, newest).await.unwrap().expect("its page");
        let km = page.details()["Kilometers"].replace(',', "").parse::<u32>().unwrap();
        assert!((1000..=50000).contains(&km), "{km}");

        for search in &searches {
            let found = site.search(search, 1).await.unwrap();
            let newest = found.listings().first().expect("a listing");
            let page = site.listing(search.section(), newest).await.unwrap().expect("its page");

            assert!(
                found.listings().iter().all(|listing| listing
                    .location()
                    .is_some_and(|place| place.ends_with("Dubai"))),
                "{}",
                search.describe()
            );
            assert!(
                found.listings().iter().all(|listing| listing.url().contains("/rental-cars/")
                    == (search.section() == Section::RentalCars)),
                "{}",
                search.describe()
            );
            assert_eq!(page.listing().url(), newest.url(), "{}", search.describe());
            assert_eq!(
                page.listing().price(),
                newest.price(),
                "{}",
                search.describe()
            );
            assert!(page.listing().location().is_some(), "{}", search.describe());
            assert!(!page.description().is_empty(), "{}", search.describe());

            photos.extend(page.photos().first().cloned());
        }

        let second = site.search(&small_suvs, 2).await.unwrap();
        let photo = site.photo(&photos[0]).await.unwrap();

        assert!(!second.listings().is_empty());
        assert!(!photo.bytes().is_empty());
    }
}
