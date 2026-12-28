pub mod answers;
pub mod challenge;
pub mod road;
pub mod solver;
#[cfg(test)]
mod testing;
pub mod visitor;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use counterparty::taking::photos::{Photo, PhotoSource, PhotoUnread};
use noon_actions::site::{Site as Port, SiteError as PortError};
use noon_domain::product::{Product, ProductPage, Sku};
use noon_domain::search::Search;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tracing::{info, warn};
use url::form_urlencoded;
use web::Mismatch;
use web::client::{ClientError, Method, Request, Response};
pub use web::impersonating::Profile;
use web::impersonating::{Client, Config as RoadConfig};
use web::limiter::Limiter;
use web::session::Session;

use crate::challenge::{Challenge, ImageForm, SITE};
use crate::road::Road;
use crate::solver::{NoSolver, Solver, SolverError, TwoCaptcha};
use crate::visitor::Visitor;

const ATTEMPTS: usize = 8;

// photos come from the image host, which no page waits for and which needs no pause between them
const PHOTOS_AT_ONCE: usize = 4;

// pages the counterparty asks for, the most pressing last. A search is one page and all a new order has to go by, so it goes
// before what other orders have still to read
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Product,
    Search,
}

// the pace holds for the whole counterparty: every order it looks for shares the one site
#[derive(Clone, Debug)]
pub struct Config {
    // the browsers the site presents, in the order it tries them: a challenged one steps back for the next
    pub profiles: Vec<Profile>,
    pub timeout: Duration,
    pub at_once: usize,
    pub interval: Duration,
    pub cookies: PathBuf,
    pub proxy: Option<String>,
    pub solver_key: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: Profile::preferred().to_vec(),
            timeout: Duration::from_secs(25),
            at_once: 2,
            interval: Duration::from_millis(500),
            cookies: PathBuf::from("data/noon-cookies.json"),
            proxy: None,
            solver_key: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(transparent)]
    Parsed(#[from] Mismatch),
    #[error(transparent)]
    Solver(#[from] SolverError),
    #[error(transparent)]
    Road(#[from] web::impersonating::Error),
    #[error("noon.com answered {url} with {code}")]
    Answered { url: String, code: u16 },
    #[error("noon.com let no browser in to {url}, in {attempts} attempts")]
    ShutOut { url: String, attempts: usize },
    #[error("the site was given no browser profile to present, so noon.com can't be read")]
    NoProfile,
}

impl From<Error> for PortError {
    fn from(error: Error) -> Self {
        match error {
            Error::Parsed(mismatch) => PortError::Changed {
                reason: mismatch.to_string(),
            },
            other @ (Error::Client(_)
            | Error::Solver(_)
            | Error::Road(_)
            | Error::Answered { .. }
            | Error::ShutOut { .. }
            | Error::NoProfile) => PortError::Unread {
                reason: other.to_string(),
            },
        }
    }
}

pub struct NoonSite {
    limiter: Limiter<Priority>,
    photo_limiter: Limiter<()>,
    roads: Vec<Arc<dyn Road>>,
    // who is at noon's door now
    visitor: Mutex<Arc<Visitor>>,
    solver: Arc<dyn Solver>,
    cookies: PathBuf,
}

impl NoonSite {
    pub fn new(config: Config) -> Result<Self, Error> {
        let api = Arc::new(web::client::Client::new(config.timeout));
        let solver: Arc<dyn Solver> = match &config.solver_key {
            Some(key) => Arc::new(TwoCaptcha::new(key.clone(), api)),
            None => Arc::new(NoSolver),
        };

        let mut roads: Vec<Arc<dyn Road>> = Vec::new();

        for profile in &config.profiles {
            let road = Client::new(RoadConfig {
                profile: *profile,
                timeout: config.timeout,
                proxy: config.proxy.clone(),
            })?;

            roads.push(Arc::new(road));
        }

        Self::with_roads(config, roads, solver)
    }

    pub fn with_roads(
        config: Config,
        roads: Vec<Arc<dyn Road>>,
        solver: Arc<dyn Solver>,
    ) -> Result<Self, Error> {
        let Some(first) = roads.first() else {
            return Err(Error::NoProfile);
        };

        // each browser names itself in its own headers, so the session keeps only the cookies
        let session = Session::resumed(&config.cookies, "");
        let visitor = Visitor::new(0, Arc::clone(first), session);

        Ok(Self {
            limiter: Limiter::new(config.at_once, config.interval),
            photo_limiter: Limiter::new(PHOTOS_AT_ONCE, Duration::ZERO),
            roads,
            visitor: Mutex::new(Arc::new(visitor)),
            solver,
            cookies: config.cookies,
        })
    }

    pub async fn search(&self, search: &Search) -> Result<Vec<Product>, Error> {
        let url = answers::search_url(search);
        let response = self.send(&Request::get(&url), Priority::Search).await?;

        match response.status() {
            200 => {
                let answered = answered(&url, &response)?;

                Ok(answers::listed(search, answered, &url)?)
            }
            // noon has no list for words that name a department ("book"): it sends a person to the department
            404 => {
                let said = answers::has_nothing(answered(&url, &response)?, &url)?;

                warn!(
                    search = search.describe(),
                    said, "noon has no list for the search, so it found nothing"
                );

                Ok(Vec::new())
            }
            code => Err(Error::Answered { url, code }),
        }
    }

    pub async fn product(&self, sku: &Sku) -> Result<Option<ProductPage>, Error> {
        let url = answers::product_url(sku);
        let response = self.send(&Request::get(&url), Priority::Product).await?;

        match response.status() {
            200 => {
                let answered = answered(&url, &response)?;

                Ok(Some(answers::page(answered, &url)?))
            }
            404 | 410 => {
                answers::has_nothing(answered(&url, &response)?, &url)?;

                Ok(None)
            }
            code => Err(Error::Answered { url, code }),
        }
    }

    pub async fn photo(&self, url: &str) -> Result<Photo, Error> {
        let _turn = self.photo_limiter.turn(()).await;
        let image = self.visitor().await.fetch(url).await?;

        Ok(Photo::new(image.media_type(), image.bytes().to_vec()))
    }

    async fn send(&self, request: &Request, priority: Priority) -> Result<Response, Error> {
        let url = request.url().to_owned();

        for _ in 0..ATTEMPTS {
            let _turn = self.limiter.turn(priority).await;

            let visitor = self.visitor().await;

            // a browser Akamai won't take may be left with no answer at all, so the next call asks as another
            let response = match self.ask(&visitor, request.clone()).await {
                Ok(response) => response,
                Err(error) => {
                    self.replace(&visitor).await;

                    return Err(error.into());
                }
            };

            let Some(challenge) = challenge::detect(&response) else {
                // noon is telling the counterparty to slow down: another browser would only ask it for more
                if matches!(response.status(), 429 | 503) {
                    self.limiter.challenged();

                    return Err(Error::Answered {
                        url,
                        code: response.status(),
                    });
                }

                self.limiter.read();

                return Ok(response);
            };

            self.limiter.challenged();

            // a challenge that can't be cleared stays with the browser that met it
            if let Err(error) = self.clear(&visitor, challenge).await {
                self.replace(&visitor).await;

                return Err(error);
            }
        }

        Err(Error::ShutOut {
            url,
            attempts: ATTEMPTS,
        })
    }

    async fn clear(&self, visitor: &Arc<Visitor>, challenge: Challenge) -> Result<(), Error> {
        match challenge {
            Challenge::Behavior | Challenge::Refusal => {
                let Some(next) = self.replace(visitor).await else {
                    return Ok(());
                };

                // the home page gives a new browser its first cookies, but it can do without: the answer is asked for
                // again regardless
                if let Err(error) = self.ask(&next, Request::get(&format!("{SITE}/uae-en/"))).await
                {
                    warn!(%error, "the home page gave no cookies, so the new browser asks without");
                }
            }
            Challenge::Image(form) => {
                let image = visitor.fetch(&form.image).await?;
                let answer = self.solver.image(image.bytes()).await?;

                self.submit(visitor, &form, &answer).await?;
            }
        }

        Ok(())
    }

    async fn submit(
        &self,
        visitor: &Arc<Visitor>,
        form: &ImageForm,
        answer: &str,
    ) -> Result<(), Error> {
        let body = {
            let mut query = form_urlencoded::Serializer::new(String::new());

            for (name, value) in &form.fields {
                query.append_pair(name, value);
            }

            query.append_pair(&form.answer_field, answer);

            query.finish()
        };

        let request = match form.method {
            Method::Get => Request::get(&format!("{}?{body}", form.action)),
            Method::Post => Request::post(&form.action, body)
                .with_header("content-type", "application/x-www-form-urlencoded"),
        };

        self.ask(visitor, request).await?;

        Ok(())
    }

    async fn visitor(&self) -> Arc<Visitor> {
        Arc::clone(&*self.visitor.lock().await)
    }

    async fn ask(&self, visitor: &Arc<Visitor>, request: Request) -> Result<Response, ClientError> {
        let response = visitor.send(request).await?;

        // an answer can come after its browser was replaced, and the next run is to go on as the one at the door
        if Arc::ptr_eq(visitor, &self.visitor().await)
            && let Err(error) = visitor.session().save(&self.cookies, OffsetDateTime::now_utc())
        {
            warn!(%error, path = %self.cookies.display(), "the noon cookies can't be saved");
        }

        Ok(response)
    }

    // the next browser comes in the place of one turned away, with no cookies yet. None when the one turned away was
    // replaced already: calls made side by side are turned away together
    async fn replace(&self, turned_away: &Arc<Visitor>) -> Option<Arc<Visitor>> {
        let mut visitor = self.visitor.lock().await;

        if !Arc::ptr_eq(&visitor, turned_away) {
            return None;
        }

        let place = (turned_away.place() + 1) % self.roads.len();
        let next = Visitor::new(place, Arc::clone(&self.roads[place]), Session::new(""));

        info!(
            profile = next.profile().name(),
            "the site presents another browser, as the one before wasn't let in"
        );
        *visitor = Arc::new(next);

        Some(Arc::clone(&visitor))
    }
}

fn answered<'a>(url: &str, response: &'a Response) -> Result<&'a str, Mismatch> {
    std::str::from_utf8(response.body())
        .map_err(|_| Mismatch::new(url, "an answer that isn't text"))
}

#[async_trait]
impl Port for NoonSite {
    async fn search(&self, search: &Search) -> Result<Vec<Product>, PortError> {
        Ok(NoonSite::search(self, search).await?)
    }

    async fn product(&self, sku: &Sku) -> Result<Option<ProductPage>, PortError> {
        Ok(NoonSite::product(self, sku).await?)
    }
}

#[async_trait]
impl PhotoSource for NoonSite {
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        NoonSite::photo(self, url).await.map_err(|error| PhotoUnread::new(&error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use noon_domain::price::Aed;

    use super::*;
    use crate::testing::{FakeRoad, FakeSolver, behavioral, listed};

    fn config() -> Config {
        Config {
            cookies: std::env::temp_dir()
                .join(format!("scavenger-noon-site-{}.json", std::process::id())),
            interval: Duration::from_millis(1),
            ..Config::default()
        }
    }

    #[tokio::test]
    async fn a_challenge_rotates_the_road_and_the_search_is_read_on_the_next_one() {
        let first = FakeRoad::new(Profile::Chrome131);
        let second = FakeRoad::new(Profile::Chrome143);
        first.answer(behavioral()).await;
        second.answer(listed("office chair")).await;

        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(first.clone()), Arc::new(second.clone())],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        let search = Search::new("office chair", Some(Aed::new(700, 0)));
        let products = site.search(&search).await.unwrap();

        assert_eq!(
            products.iter().map(|product| product.sku().as_str()).collect::<Vec<_>>(),
            ["Z34A2D5A0CF36C8702691Z"]
        );
        assert_eq!(*first.asked.lock().await, [capped()]);

        let asked = second.asked.lock().await.clone();

        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0], "https://www.noon.com/uae-en/");
        assert_eq!(asked[1], capped());
    }

    #[tokio::test]
    async fn a_search_goes_before_the_pages_other_orders_wait_for() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.never_answers().await;

        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(road.clone())],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        let first = Sku::new("N10000001A");
        let second = Sku::new("N20000002A");
        let chairs = Search::new("office chair", None);

        let (first_read, second_read, searched) = tokio::join!(
            site.product(&first),
            site.product(&second),
            site.search(&chairs)
        );

        assert!(first_read.is_err() && second_read.is_err() && searched.is_err());
        assert_eq!(
            *road.asked.lock().await,
            [
                answers::product_url(&first),
                answers::search_url(&chairs),
                answers::product_url(&second),
            ]
        );
    }

    #[tokio::test]
    async fn a_challenge_on_every_attempt_is_unread_and_the_pause_grows() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.always_challenges().await;

        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(road.clone())],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        let error = site.search(&Search::new("office chair", None)).await.unwrap_err();
        let asked = road.asked.lock().await.clone();
        let searches = asked.iter().filter(|url| url.contains("/_svc/")).count();

        assert_eq!(
            error.to_string(),
            format!("noon.com let no browser in to {}, in 8 attempts", roof())
        );
        assert_eq!(searches, ATTEMPTS);
        assert!(site.limiter.pause() > Duration::ZERO);
    }

    #[tokio::test]
    async fn an_image_captcha_goes_to_the_solver_and_its_answer_back_to_the_form() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.answer(captcha()).await;
        road.answer(listed("office chair")).await;

        let solver = FakeSolver::new();
        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(road.clone())],
            Arc::new(solver.clone()),
        )
        .unwrap();

        let products = site.search(&Search::new("office chair", None)).await.unwrap();

        assert_eq!(products.len(), 1);
        assert_eq!(*solver.images.lock().await, [b"captcha".to_vec()]);
        assert_eq!(
            *road.asked.lock().await,
            [
                "https://www.noon.com/_svc/catalog/api/v3/u/search?q=office+chair&limit=50&page=1&sort%5Bby%5D=popularity&sort%5Bdir%5D=desc".to_owned(),
                "https://www.noon.com/_sec/captcha/verify?token=AAQAAAAO&timestamp=1797455102&answer=w9h5k".to_owned(),
                "https://www.noon.com/_svc/catalog/api/v3/u/search?q=office+chair&limit=50&page=1&sort%5Bby%5D=popularity&sort%5Bdir%5D=desc".to_owned(),
            ]
        );
        assert_eq!(
            *road.fetched.lock().await,
            ["https://www.noon.com/_sec/captcha/image?token=AAQAAAAO"]
        );
    }

    #[tokio::test]
    async fn a_new_browser_starts_without_cookies_and_sends_those_the_home_page_gives_it() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.cookie("nguestv2=abc").await;
        road.answer(behavioral()).await;
        road.answer(listed("office chair")).await;

        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(road.clone())],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        site.search(&Search::new("office chair", None)).await.unwrap();

        let cookies = road.cookie_headers.lock().await.clone();

        assert_eq!(cookies, [None, None, Some("nguestv2=abc".to_owned())]);
    }

    #[tokio::test]
    async fn a_product_noon_no_longer_has_is_none_and_one_it_will_not_name_is_changed() {
        let gone = FakeRoad::new(Profile::Chrome131);
        gone.status(404, "{\"userMessage\":\"Page not found\"}").await;

        let wordless = FakeRoad::new(Profile::Chrome131);
        wordless.status(200, r#"{"product":{"variants":[]}}"#).await;

        let site = |road: &FakeRoad| {
            NoonSite::with_roads(
                config(),
                vec![Arc::new(road.clone())],
                Arc::new(FakeSolver::new()),
            )
            .unwrap()
        };

        assert_eq!(
            site(&gone).product(&Sku::new("Z34A2D5A0CF36C8702691Z")).await.unwrap(),
            None
        );
        assert_eq!(
            site(&wordless)
                .product(&Sku::new("Z34A2D5A0CF36C8702691Z"))
                .await
                .unwrap_err()
                .to_string(),
            "https://www.noon.com/_svc/catalog/api/v3/product/Z34A2D5A0CF36C8702691Z no longer \
             parses: a product with no title"
        );
    }

    #[tokio::test]
    async fn a_refusal_with_no_page_slows_the_site_down_and_is_unread() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.status(429, "{\"userMessage\":\"Too many requests\"}").await;

        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(road.clone())],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        let error = site.search(&Search::new("office chair", None)).await.unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("noon.com answered {} with 429", roof())
        );
        assert_eq!(road.asked.lock().await.len(), 1);
        assert!(site.limiter.pause() > Duration::ZERO);
    }

    #[tokio::test]
    async fn a_browser_refused_or_left_with_no_answer_gives_way_to_the_next() {
        let refused = FakeRoad::new(Profile::Chrome131);
        let unanswered = FakeRoad::new(Profile::Chrome143);
        let welcome = FakeRoad::new(Profile::Chrome124);
        refused.answer(crate::testing::answer(403, "Access Denied")).await;
        unanswered.never_answers().await;

        let site = NoonSite::with_roads(
            config(),
            vec![
                Arc::new(refused.clone()),
                Arc::new(unanswered.clone()),
                Arc::new(welcome.clone()),
            ],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        let search = Search::new("office chair", None);

        // the refused browser gives way at once, and the one with no answer by the next call
        let error = site.search(&search).await.unwrap_err();
        let products = site.search(&search).await.unwrap();

        assert_eq!(
            error.to_string(),
            format!("{} did not answer: it timed out", roof())
        );
        assert_eq!(products.len(), 1);
        assert_eq!(*refused.asked.lock().await, [roof()]);
        assert_eq!(*welcome.asked.lock().await, [roof()]);
    }

    #[tokio::test(start_paused = true)]
    async fn calls_turned_away_together_change_the_browser_once_and_leave_it_no_cookies() {
        let turned_away = FakeRoad::new(Profile::Chrome131);
        let welcome = FakeRoad::new(Profile::Chrome143);
        let spare = FakeRoad::new(Profile::Chrome124);
        turned_away.cookie("guard=old").await;
        turned_away.always_challenges().await;
        turned_away.takes(Duration::from_secs(1)).await;

        let site = NoonSite::with_roads(
            config(),
            vec![
                Arc::new(turned_away.clone()),
                Arc::new(welcome.clone()),
                Arc::new(spare.clone()),
            ],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        let chairs = Search::new("office chair", None);
        let desks = Search::new("office desk", None);
        let (chairs, desks) = tokio::join!(site.search(&chairs), site.search(&desks));

        assert!(chairs.is_ok() && desks.is_ok());
        assert_eq!(turned_away.asked.lock().await.len(), 2);
        assert_eq!(*welcome.cookie_headers.lock().await, [None, None, None]);
        assert!(spare.asked.lock().await.is_empty());
    }

    #[tokio::test]
    async fn an_address_noon_no_longer_answers_is_changed_and_never_an_empty_list() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.answer(Response::new(
            404,
            "text/plain",
            b"404 page not found".to_vec(),
        ))
        .await;

        let site =
            NoonSite::with_roads(config(), vec![Arc::new(road)], Arc::new(FakeSolver::new()))
                .unwrap();

        let error = site.search(&Search::new("office chair", None)).await.unwrap_err();

        assert_eq!(
            PortError::from(error),
            PortError::Changed {
                reason: format!(
                    "{} no longer parses: a 404 that isn't the catalog's own",
                    roof()
                ),
            }
        );
    }

    #[tokio::test]
    async fn a_query_that_names_a_department_lists_nothing_and_a_photo_is_read_by_bytes() {
        let road = FakeRoad::new(Profile::Chrome131);
        road.status(404, "{\"userMessage\":\"Page not found\"}").await;

        let site = NoonSite::with_roads(
            config(),
            vec![Arc::new(road.clone())],
            Arc::new(FakeSolver::new()),
        )
        .unwrap();

        assert!(site.search(&Search::new("book", None)).await.unwrap().is_empty());

        let photo = site.photo("https://f.nooncdn.com/p/pzsku/x.jpg").await.unwrap();

        assert_eq!(
            (photo.media_type(), photo.bytes()),
            ("image/png", &b"captcha"[..])
        );
        assert!(road.asked.lock().await[0].contains("q=book"));
    }

    #[tokio::test]
    #[ignore = "reads noon.com"]
    async fn the_live_site_reads_a_search_its_first_product_and_a_photo() {
        let cookies =
            std::env::temp_dir().join(format!("scavenger-noon-live-{}.json", std::process::id()));
        let site = NoonSite::new(Config {
            cookies: cookies.clone(),
            ..Config::default()
        })
        .unwrap();
        let search = Search::new("office chair", Some(Aed::new(700, 0)));

        let products = site.search(&search).await.unwrap();
        let first = products.first().expect("a product");
        let page = site.product(first.sku()).await.unwrap().expect("a product page");
        let offer = page.offer(first).expect("an offer");

        assert!(products.iter().all(|product| search.admits(product)));
        assert!(!page.details(offer).is_empty());

        let photo = site.photo(&page.photos()[0]).await.unwrap();

        assert!(!photo.bytes().is_empty());

        let _ = std::fs::remove_file(cookies);
    }

    #[tokio::test]
    #[ignore = "reads noon.com"]
    async fn the_live_site_reads_a_sample_of_goods_as_the_counterparty_will() {
        let cookies =
            std::env::temp_dir().join(format!("scavenger-noon-sample-{}.json", std::process::id()));
        let site = NoonSite::new(Config {
            cookies: cookies.clone(),
            ..Config::default()
        })
        .unwrap();

        let goods = [
            ("iphone 15 128gb", 2600),
            ("macbook air m2", 2500),
            ("samsung 55 inch 4k tv", 6000),
            ("air fryer philips", 1500),
            ("office chair ergonomic", 1000),
            ("nike air force 1", 700),
            ("cerave moisturizing cream", 300),
            ("nestle water 1.5l pack", 400),
            ("lego technic", 2600),
            ("levis 501 jeans", 700),
            ("mens formal shirt", 80),
            ("ladies abaya", 130),
            ("adidas running shoes", 400),
            ("atomic habits book", 250),
            ("pampers size 4", 350),
            ("blackout curtains", 100),
        ];

        for (words, dirhams) in goods {
            let search = Search::new(words, Some(Aed::new(dirhams, 0)));
            let products = site.search(&search).await.unwrap();
            let first = products.first().expect("a product");
            let page = site.product(first.sku()).await.unwrap().expect("a product page");
            let offer = page.offer(first).expect("an offer");

            assert!(
                products.iter().all(|product| search.admits(product)),
                "{words}"
            );
            assert!(!page.photos().is_empty(), "{words}");
            assert_eq!(page.product(first, offer).price(), first.price(), "{words}");
            assert!(!page.details(offer).is_empty(), "{words}");

            let photo = site.photo(&page.photos()[0]).await.unwrap();

            assert!(!photo.bytes().is_empty(), "{words}");
        }

        let _ = std::fs::remove_file(cookies);
    }

    fn roof() -> String {
        "https://www.noon.com/_svc/catalog/api/v3/u/search?q=office+chair&limit=50&page=1&sort%5Bby%5D=popularity&sort%5Bdir%5D=desc".to_owned()
    }

    fn capped() -> String {
        "https://www.noon.com/_svc/catalog/api/v3/u/search?q=office+chair&limit=50&page=1&sort%5Bby%5D=popularity&sort%5Bdir%5D=desc&f%5Bprice%5D%5Bmax%5D=700.00".to_owned()
    }

    fn captcha() -> Response {
        crate::testing::answer(
            200,
            r#"<div id="sec-captcha-container">
                <form method="get" action="/_sec/captcha/verify">
                    <input type="hidden" name="token" value="AAQAAAAO" />
                    <input type="hidden" name="timestamp" value="1797455102" />
                    <img src="/_sec/captcha/image?token=AAQAAAAO" />
                    <input type="text" name="answer" />
                </form>
            </div>"#,
        )
    }
}
