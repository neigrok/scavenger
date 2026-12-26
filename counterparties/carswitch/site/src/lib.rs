pub mod names;
pub mod pages;
pub mod solver;
pub mod two_captcha;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use carswitch_domain::listing::Listing;
use carswitch_domain::market::MARKET;
use time::OffsetDateTime;
use tracing::info;
use used_cars_actions::ad_page::AdPage;
use used_cars_actions::site::AdPages;
use used_cars_domain::ad::{Ad, ListingId};
use used_cars_domain::catalogue::{BodySlug, Catalogue};
use used_cars_domain::market::Market;
use web::Mismatch;
use web::browser::{Chromium, Door, DoorError, Succeeded};
use web::client::{Action, Ask, Client, ClientError, Document, Outcome, Road};
use web::limiter::Limiter;
use web::session::{Cookie, Session};

use crate::names::Names;
use crate::solver::{NoSolver, Solver, SolverError, Wall};
use crate::two_captcha::TwoCaptcha;

pub const SITE: &str = "https://carswitch.com";

pub const CHROME: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                         Chrome/131.0.0.0 Safari/537.36";

const HOST: &str = "carswitch.com";

// pages the counterparty asks for, the most pressing last: a delivery comes before a walk, whatever order they arrive in
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Walk,
    Latest,
    HotAd,
    Delivery,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub user_agent: String,
    pub chrome: Option<PathBuf>,
    pub headless: bool,
    pub two_captcha_key: Option<String>,
    pub timeout: Duration,
    pub interval: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            user_agent: CHROME.to_owned(),
            chrome: None,
            headless: true,
            two_captcha_key: None,
            timeout: Duration::from_secs(30),
            interval: Duration::from_secs(1),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SiteError {
    #[error(transparent)]
    Road(#[from] ClientError),
    #[error(transparent)]
    Door(#[from] DoorError),
    #[error(transparent)]
    Solver(#[from] SolverError),
    #[error(transparent)]
    Parsed(#[from] Mismatch),
    #[error("carswitch.com has no page at {url}")]
    Gone { url: String },
    #[error("carswitch.com challenged {url}, and nothing cleared it")]
    Challenged { url: String },
    #[error(
        "carswitch.com walled {url} with a page that names nothing a solver could answer it by"
    )]
    Unanswerable { url: String },
}

pub struct Site {
    session: Session,
    limiter: Limiter<Priority>,
    road: Arc<dyn Road>,
    door: Arc<dyn Door>,
    solver: Arc<dyn Solver>,
    names: Names,
}

impl Site {
    pub fn new(config: Config) -> Self {
        let door = Arc::new(Chromium::new(
            config.chrome.clone(),
            config.headless,
            config.user_agent.clone(),
            Arc::new(Succeeded),
            None,
        ));

        // 2Captcha is asked again every 5 s, as it asks, for up to 3 minutes
        let solver: Arc<dyn Solver> = match &config.two_captcha_key {
            Some(key) => Arc::new(TwoCaptcha::new(
                key,
                TwoCaptcha::API,
                &config.user_agent,
                Duration::from_secs(5),
                Duration::from_secs(180),
            )),
            None => Arc::new(NoSolver),
        };

        let road = Arc::new(Client::new(config.timeout));

        Self::with_roads(config, road, door, solver)
    }

    pub fn with_roads(
        config: Config,
        road: Arc<dyn Road>,
        door: Arc<dyn Door>,
        solver: Arc<dyn Solver>,
    ) -> Self {
        Self {
            session: Session::new(&config.user_agent),
            limiter: Limiter::new(1, config.interval),
            road,
            door,
            solver,
            names: Names::default(),
        }
    }

    pub async fn latest(&self, page: u16) -> Result<Listing, SiteError> {
        let mut url = format!("{SITE}/uae/used-cars/search?sort=latest");

        if page > 1 {
            url.push_str(&format!("&page={page}"));
        }

        let document = self.listed(&url, Priority::Latest).await?;

        Ok(pages::listing::read(
            document.html(),
            &url,
            None,
            &self.names,
        )?)
    }

    pub async fn body(&self, body: &BodySlug, page: u16) -> Result<Listing, SiteError> {
        let mut url = format!("{SITE}/uae/used-cars/{body}-for-sale-in-uae");

        if page > 1 {
            url.push_str(&format!("?page={page}"));
        }

        let document = self.listed(&url, Priority::Walk).await?;

        Ok(pages::listing::read(
            document.html(),
            &url,
            Some(body),
            &self.names,
        )?)
    }

    pub async fn find(&self, listing: &ListingId) -> Result<Option<Ad>, SiteError> {
        let url = format!("{SITE}/uae/used-cars/search?keyword={listing}");
        let document = self.listed(&url, Priority::HotAd).await?;

        if pages::listing::matches_nothing(document.html(), &url)? {
            return Ok(None);
        }

        let listed = pages::listing::read(document.html(), &url, None, &self.names)?;

        Ok(listed.ads().iter().find(|ad| ad.listing() == listing).cloned())
    }

    pub async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError> {
        let Some(document) = self.document(ad.url(), Priority::Delivery).await? else {
            return Ok(None);
        };

        Ok(pages::ad_page::read(
            document.html(),
            ad.url(),
            &self.names,
            OffsetDateTime::now_utc(),
        )?)
    }

    pub async fn catalogue(&self) -> Result<Catalogue, SiteError> {
        let sitemap = format!("{SITE}/sitemap/listing_pages_en.xml");
        let sitemap = self.listed(&sitemap, Priority::Walk).await?;

        let search = format!("{SITE}/uae/used-cars/search");
        let search = self.listed(&search, Priority::Walk).await?;

        Ok(pages::catalogue::read(
            sitemap.html(),
            search.html(),
            &self.names,
            sitemap.url(),
        )?)
    }

    async fn document(&self, url: &str, priority: Priority) -> Result<Option<Document>, SiteError> {
        let mut solved = false;

        loop {
            let _turn = self.limiter.turn(priority).await;

            let ask = Ask {
                url: url.to_owned(),
                user_agent: self.session.user_agent().to_owned(),
                cookie: self.session.cookie_header(HOST, OffsetDateTime::now_utc()),
            };

            let reply = self.road.get(ask).await?;

            for cookie in &reply.set_cookies {
                self.session.absorb(HOST, cookie, OffsetDateTime::now_utc());
            }

            match reply.outcome {
                Outcome::Page(document) => {
                    self.limiter.read();
                    return Ok(Some(document));
                }
                Outcome::Gone => {
                    self.limiter.read();
                    return Ok(None);
                }
                Outcome::Blocked(Action::Challenge) => {
                    self.limiter.challenged();

                    match self.door.read(url, &self.session).await {
                        Ok(document) => {
                            self.limiter.read();
                            return Ok(Some(document));
                        }
                        Err(DoorError::Challenged {
                            page: Some(page), ..
                        }) if !solved => {
                            self.solve(&page).await?;
                            solved = true;
                        }
                        Err(error) => return Err(SiteError::Door(error)),
                    }
                }
                Outcome::Blocked(Action::Captcha(page)) => {
                    self.limiter.challenged();

                    if solved {
                        return Err(SiteError::Challenged {
                            url: url.to_owned(),
                        });
                    }

                    self.solve(&page).await?;
                    solved = true;
                }
            }
        }
    }

    async fn listed(&self, url: &str, priority: Priority) -> Result<Document, SiteError> {
        self.document(url, priority).await?.ok_or_else(|| SiteError::Gone {
            url: url.to_owned(),
        })
    }

    // the wall the page draws goes to the solver, and the token it brings carries the requests after it
    async fn solve(&self, page: &Document) -> Result<(), SiteError> {
        let Some(wall) = Wall::read(page) else {
            return Err(SiteError::Unanswerable {
                url: page.url().to_owned(),
            });
        };

        let token = self.solver.token(&wall).await?;
        self.session.keep(Cookie::new(token.name(), token.value(), HOST));

        info!(url = page.url(), "a captcha was answered");

        Ok(())
    }
}

#[async_trait::async_trait]
impl carswitch_actions::site::Site for Site {
    async fn catalogue(&self) -> Result<Catalogue, used_cars_actions::site::SiteError> {
        Site::catalogue(self).await.map_err(unread)
    }

    async fn search(&self) -> Result<Listing, used_cars_actions::site::SiteError> {
        self.search_listing().await.map_err(unread)
    }

    async fn latest(&self, page: u16) -> Result<Listing, used_cars_actions::site::SiteError> {
        Site::latest(self, page).await.map_err(unread)
    }

    async fn body(
        &self,
        body: &BodySlug,
        page: u16,
    ) -> Result<Listing, used_cars_actions::site::SiteError> {
        Site::body(self, body, page).await.map_err(unread)
    }

    async fn find(
        &self,
        listing: &ListingId,
    ) -> Result<Option<Ad>, used_cars_actions::site::SiteError> {
        Site::find(self, listing).await.map_err(unread)
    }
}

#[async_trait::async_trait]
impl AdPages for Site {
    fn market(&self) -> Market {
        MARKET
    }

    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, used_cars_actions::site::SiteError> {
        Site::ad_page(self, ad).await.map_err(unread)
    }
}

fn unread(error: SiteError) -> used_cars_actions::site::SiteError {
    match error {
        SiteError::Parsed(mismatch) => used_cars_actions::site::SiteError::Changed {
            site: MARKET.domain(),
            reason: mismatch.to_string(),
        },
        other @ (SiteError::Road(_)
        | SiteError::Door(_)
        | SiteError::Solver(_)
        | SiteError::Gone { .. }
        | SiteError::Challenged { .. }
        | SiteError::Unanswerable { .. }) => used_cars_actions::site::SiteError::Unread {
            site: MARKET.domain(),
            reason: other.to_string(),
        },
    }
}

impl Site {
    pub async fn search_listing(&self) -> Result<Listing, SiteError> {
        let url = format!("{SITE}/uae/used-cars/search");
        let document = self.listed(&url, Priority::Walk).await?;

        Ok(pages::listing::read(
            document.html(),
            &url,
            None,
            &self.names,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;
    use crate::solver::Token;
    use web::client::{Action, Outcome, Reply};

    const LISTED: &str = r#"<html><body>
<h1>1 Used cars for sale in UAE</h1>
<script type="application/ld+json" id="id-item-list-schema">
{"@type":"ItemList","itemListElement":[{"url":"https://carswitch.com/dubai/used-car/toyota/camry/2020/912717","mainEntity":{"brand":{"name":"Toyota"},"model":"Camry","vehicleModelDate":"2020","mileageFromOdometer":{"value":84000},"vehicleTransmission":"Automatic","offers":{"price":"55000"}}}]}
</script>
</body></html>"#;

    fn config() -> Config {
        Config {
            interval: Duration::from_millis(1),
            ..Config::default()
        }
    }

    struct FakeRoad {
        replies: Mutex<VecDeque<Outcome>>,
        asks: Mutex<Vec<Ask>>,
    }

    impl FakeRoad {
        fn new(replies: Vec<Outcome>) -> Self {
            Self {
                replies: Mutex::new(replies.into()),
                asks: Mutex::new(Vec::new()),
            }
        }

        fn asks(&self) -> Vec<Ask> {
            self.asks.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Road for FakeRoad {
        async fn get(&self, ask: Ask) -> Result<Reply, ClientError> {
            self.asks.lock().unwrap().push(ask);

            let outcome = self.replies.lock().unwrap().pop_front().unwrap_or(Outcome::Gone);

            Ok(Reply {
                outcome,
                set_cookies: Vec::new(),
            })
        }

        async fn post(
            &self,
            ask: Ask,
            _body: String,
            _content_type: &str,
        ) -> Result<Reply, ClientError> {
            self.asks.lock().unwrap().push(ask);

            Ok(Reply {
                outcome: Outcome::Gone,
                set_cookies: Vec::new(),
            })
        }
    }

    struct FakeDoor {
        document: String,
        reads: Mutex<Vec<String>>,
    }

    impl FakeDoor {
        fn new(document: &str) -> Self {
            Self {
                document: document.to_owned(),
                reads: Mutex::new(Vec::new()),
            }
        }

        fn reads(&self) -> usize {
            self.reads.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl Door for FakeDoor {
        async fn read(&self, url: &str, _session: &Session) -> Result<Document, DoorError> {
            self.reads.lock().unwrap().push(url.to_owned());

            Ok(Document::new(url.to_owned(), 200, self.document.clone()))
        }
    }

    struct FakeSolver {
        token: Token,
        asked: Mutex<Vec<String>>,
    }

    impl FakeSolver {
        fn new(name: &str, value: &str) -> Self {
            Self {
                token: Token::new(name, value),
                asked: Mutex::new(Vec::new()),
            }
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Solver for FakeSolver {
        async fn token(&self, wall: &Wall) -> Result<Token, SolverError> {
            self.asked.lock().unwrap().push(wall.url().to_owned());

            Ok(self.token.clone())
        }
    }

    // a captcha page, as AWS WAF draws one
    fn walled() -> Document {
        let html = r#"<script>window.gokuProps = {"key":"Big key","iv":"Big iv","context":"Big context"};</script>
            <script src="https://a1.token.awswaf.com/a1/b2/challenge.js"></script>"#;

        Document::new(
            format!("{SITE}/uae/used-cars/search?sort=latest"),
            405,
            html.to_owned(),
        )
    }

    #[tokio::test]
    async fn a_challenged_page_is_read_by_the_browser() {
        let road = Arc::new(FakeRoad::new(vec![Outcome::Blocked(Action::Challenge)]));
        let door = Arc::new(FakeDoor::new(LISTED));
        let solver = Arc::new(FakeSolver::new("aws-waf-token", "bought"));

        let site = Site::with_roads(config(), road.clone(), door.clone(), solver.clone());
        let listing = site.latest(1).await.unwrap();

        assert_eq!(listing.ads()[0].listing().as_str(), "912717");
        assert_eq!(door.reads(), 1);
        assert_eq!(solver.asked().len(), 0);
        assert_eq!(road.asks().len(), 1);
    }

    #[tokio::test]
    async fn a_captcha_is_bought_and_the_token_carries_the_next_request() {
        let page = Document::new(
            format!("{SITE}/uae/used-cars/search?sort=latest"),
            200,
            LISTED.to_owned(),
        );

        let road = Arc::new(FakeRoad::new(vec![
            Outcome::Blocked(Action::Captcha(walled())),
            Outcome::Page(page),
        ]));
        let door = Arc::new(FakeDoor::new(LISTED));
        let solver = Arc::new(FakeSolver::new("aws-waf-token", "bought"));

        let site = Site::with_roads(config(), road.clone(), door.clone(), solver.clone());
        site.latest(1).await.unwrap();

        let asks = road.asks();

        assert_eq!(asks.len(), 2);
        assert_eq!(asks[0].cookie, None);
        assert_eq!(asks[1].cookie.as_deref(), Some("aws-waf-token=bought"));
        assert_eq!(door.reads(), 0);
        assert_eq!(
            solver.asked(),
            [format!("{SITE}/uae/used-cars/search?sort=latest")]
        );
    }

    #[tokio::test]
    async fn a_captcha_that_does_not_clear_leaves_the_page_unread() {
        let road = Arc::new(FakeRoad::new(vec![
            Outcome::Blocked(Action::Captcha(walled())),
            Outcome::Blocked(Action::Captcha(walled())),
        ]));
        let door = Arc::new(FakeDoor::new(LISTED));
        let solver = Arc::new(FakeSolver::new("aws-waf-token", "bought"));

        let site = Site::with_roads(config(), road, door, solver);
        let error = site.latest(1).await.unwrap_err();

        assert!(matches!(error, SiteError::Challenged { .. }));
    }

    #[tokio::test]
    async fn a_keyword_page_answers_with_the_ad_it_names_or_says_that_none_matches() {
        let words = r#"<script>{"heading":"No cars match your search"}</script>"#;
        let heading = "<h2>No cars match your search</h2>";
        let pages = [
            format!("{LISTED}{words}"),
            format!("{heading}{words}"),
            words.to_owned(),
        ];
        let road = Arc::new(FakeRoad::new(
            pages.map(|html| Outcome::Page(Document::new(SITE.to_owned(), 200, html))).to_vec(),
        ));
        let site = Site::with_roads(
            config(),
            road,
            Arc::new(FakeDoor::new(LISTED)),
            Arc::new(FakeSolver::new("aws-waf-token", "bought")),
        );

        let found = site.find(&ListingId::new("912717")).await.unwrap();

        assert_eq!(found.map(|ad| ad.price().amount()), Some(55000));
        assert_eq!(site.find(&ListingId::new("900001")).await.unwrap(), None);
        assert!(matches!(
            site.find(&ListingId::new("900001")).await.unwrap_err(),
            SiteError::Parsed(_)
        ));
    }
}
