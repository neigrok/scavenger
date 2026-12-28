pub mod challenge;
pub mod pages;
pub mod solver;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use amazon_actions::site::{Site as Port, SiteError as PortError};
use amazon_domain::product::{Asin, Product, ProductPage};
use amazon_domain::search::Search;
use async_trait::async_trait;
use counterparty::taking::photos::{Photo, PhotoSource, PhotoUnread};
use serde_json::json;
use time::OffsetDateTime;
use tracing::warn;
use web::Mismatch;
use web::client::{Action, Api, Ask, Client, ClientError, Document, Files, Outcome, Road};
use web::limiter::Limiter;
use web::session::Session;

use crate::challenge::{Challenge, SITE};
use crate::solver::{NoSolver, Solver, TwoCaptcha};

pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

// Amazon sets some cookies on the bare host and some on .amazon.ae; asking as www carries both
const HOST: &str = "www.amazon.ae";
const ATTEMPTS: usize = 8;

// pages the counterparty asks for, the most pressing last. A search is one page and all a new order has to go by, so it goes
// before what other orders have still to read
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Product,
    Search,
}

// photos come from the image host, which no page waits for and which needs no pause between them
const PHOTOS_AT_ONCE: usize = 8;

// the pace holds for the whole counterparty: every order it looks for shares the one site
#[derive(Clone, Debug)]
pub struct Config {
    pub user_agent: String,
    pub timeout: Duration,
    pub at_once: usize,
    pub interval: Duration,
    pub cookies: PathBuf,
    pub solver_key: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            user_agent: USER_AGENT.to_owned(),
            timeout: Duration::from_secs(30),
            at_once: 4,
            interval: Duration::from_millis(500),
            cookies: PathBuf::from("data/amazon-cookies.json"),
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
    Solver(#[from] crate::solver::SolverError),
    #[error("amazon.ae answered {url} with {code}")]
    Answered { url: String, code: u16 },
    #[error("amazon.ae kept challenging {url}")]
    Challenged { url: String },
}

impl From<Error> for PortError {
    fn from(error: Error) -> Self {
        match error {
            Error::Parsed(mismatch) => PortError::Changed {
                reason: mismatch.to_string(),
            },
            other @ (Error::Client(_)
            | Error::Solver(_)
            | Error::Answered { .. }
            | Error::Challenged { .. }) => PortError::Unread {
                reason: other.to_string(),
            },
        }
    }
}

pub struct AmazonSite {
    session: Session,
    limiter: Limiter<Priority>,
    photo_limiter: Limiter<()>,
    road: Arc<dyn Road>,
    files: Arc<dyn Files>,
    solver: Arc<dyn Solver>,
    cookies: PathBuf,
}

impl AmazonSite {
    pub fn new(config: Config) -> Self {
        let client = Arc::new(Client::new(config.timeout));
        let road: Arc<dyn Road> = client.clone();
        let files: Arc<dyn Files> = client.clone();
        let api: Arc<dyn Api> = client.clone();
        let solver: Arc<dyn Solver> = match &config.solver_key {
            Some(key) => Arc::new(TwoCaptcha::new(key.clone(), api)),
            None => Arc::new(NoSolver),
        };

        Self::with_roads(config, road, files, solver)
    }

    pub fn with_roads(
        config: Config,
        road: Arc<dyn Road>,
        files: Arc<dyn Files>,
        solver: Arc<dyn Solver>,
    ) -> Self {
        let session = Session::resumed(&config.cookies, &config.user_agent);

        Self {
            session,
            limiter: Limiter::new(config.at_once, config.interval),
            photo_limiter: Limiter::new(PHOTOS_AT_ONCE, Duration::ZERO),
            road,
            files,
            solver,
            cookies: config.cookies,
        }
    }

    pub async fn search(&self, search: &Search) -> Result<Vec<Product>, Error> {
        let url = pages::search::url(search);
        let Some(document) = self.document(&url, Priority::Search).await? else {
            return Err(Error::Parsed(Mismatch::new(&url, "the search's page")));
        };

        Ok(pages::search::read(document.html(), search, &url)?)
    }

    pub async fn product(&self, asin: &Asin) -> Result<Option<ProductPage>, Error> {
        let url = asin.url();
        let Some(document) = self.document(&url, Priority::Product).await? else {
            return Ok(None);
        };

        Ok(pages::product::read(document.html(), asin, &url)?)
    }

    pub async fn photo(&self, url: &str) -> Result<Photo, Error> {
        let _turn = self.photo_limiter.turn(()).await;
        let image = self.files.fetch(url).await?;

        Ok(Photo::new(image.media_type(), image.bytes().to_vec()))
    }

    async fn document(&self, url: &str, priority: Priority) -> Result<Option<Document>, Error> {
        for _ in 0..ATTEMPTS {
            let _turn = self.limiter.turn(priority).await;

            let reply = match self.get(url).await {
                Ok(reply) => reply,
                Err(ClientError::Status { code, .. })
                    if code == 403 || code == 429 || code == 503 =>
                {
                    self.limiter.challenged();
                    self.seed().await?;
                    continue;
                }
                Err(error) => return Err(error.into()),
            };

            self.absorb(&reply.set_cookies);

            match reply.outcome {
                Outcome::Page(document) => {
                    if let Some(challenge) = challenge::detect(document.html()) {
                        self.solve(challenge).await?;
                        self.limiter.challenged();
                        continue;
                    }

                    if challenge::is_challenge(document.html())
                        || challenge::is_block(document.html())
                    {
                        self.limiter.challenged();
                        self.seed().await?;
                        continue;
                    }

                    self.limiter.read();

                    return Ok(Some(document));
                }
                Outcome::Gone => {
                    self.limiter.read();

                    return Ok(None);
                }
                Outcome::Blocked(Action::Challenge | Action::Captcha(_)) => {
                    self.limiter.challenged();
                    self.seed().await?;
                }
            }
        }

        Err(Error::Challenged {
            url: url.to_owned(),
        })
    }

    async fn get(&self, url: &str) -> Result<web::client::Reply, ClientError> {
        self.road.get(self.ask(url)).await
    }

    async fn seed(&self) -> Result<(), Error> {
        for _ in 0..2 {
            let reply = match self.road.get(self.ask(&format!("{SITE}/"))).await {
                Ok(reply) => reply,
                Err(ClientError::Status { code: 503, .. }) => continue,
                Err(error) => return Err(error.into()),
            };

            self.absorb(&reply.set_cookies);

            match reply.outcome {
                Outcome::Page(document) => {
                    if let Some(challenge) = challenge::detect(document.html()) {
                        self.solve(challenge).await?;
                    }

                    return Ok(());
                }
                Outcome::Gone => return Ok(()),
                Outcome::Blocked(Action::Challenge | Action::Captcha(_)) => continue,
            }
        }

        Ok(())
    }

    async fn solve(&self, challenge: Challenge) -> Result<(), Error> {
        match challenge {
            Challenge::Pow { token, pow } => {
                let body = json!({ "bm-verify": token, "pow": pow }).to_string();
                let reply = self
                    .road
                    .post(
                        self.ask(&format!("{SITE}/_sec/verify?provider=interstitial")),
                        body,
                        "application/json",
                    )
                    .await?;

                self.absorb(&reply.set_cookies);
            }
            Challenge::Form { url } => {
                let reply = self.road.get(self.ask(&url)).await?;

                self.absorb(&reply.set_cookies);
            }
            Challenge::Image {
                action,
                amzn,
                amzn_r,
                image,
            } => {
                let image = self.files.fetch(&image).await?;
                let answer = self.solver.image(image.bytes()).await?;
                let url = challenge::form_url(&action, &amzn, &amzn_r, &answer);
                let reply = self.road.get(self.ask(&url)).await?;

                self.absorb(&reply.set_cookies);
            }
        }

        Ok(())
    }

    fn ask(&self, url: &str) -> Ask {
        Ask {
            url: url.to_owned(),
            user_agent: self.session.user_agent().to_owned(),
            cookie: self.session.cookie_header(HOST, OffsetDateTime::now_utc()),
        }
    }

    fn absorb(&self, cookies: &[String]) {
        let now = OffsetDateTime::now_utc();

        for cookie in cookies {
            self.session.absorb(HOST, cookie, now);
        }

        if let Err(error) = self.session.save(&self.cookies, now) {
            warn!(%error, path = %self.cookies.display(), "the amazon cookies can't be saved");
        }
    }
}

#[async_trait]
impl Port for AmazonSite {
    async fn search(&self, search: &Search) -> Result<Vec<Product>, PortError> {
        Ok(AmazonSite::search(self, search).await?)
    }

    async fn product(&self, asin: &Asin) -> Result<Option<ProductPage>, PortError> {
        Ok(AmazonSite::product(self, asin).await?)
    }
}

#[async_trait]
impl PhotoSource for AmazonSite {
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        AmazonSite::photo(self, url).await.map_err(|error| PhotoUnread::new(&error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "reads amazon.ae"]
    async fn the_live_site_reads_a_search_its_first_product_and_a_photo() {
        let cookies =
            std::env::temp_dir().join(format!("scavenger-amazon-live-{}.json", std::process::id()));
        let site = AmazonSite::new(Config {
            cookies: cookies.clone(),
            ..Config::default()
        });
        let search = Search::new("floor lamp", Some(amazon_domain::price::Aed::new(200, 0)));

        let products = site.search(&search).await.unwrap();
        let first = products.first().expect("a product");
        let page = site.product(first.asin()).await.unwrap().expect("a product page");

        assert!(products.iter().all(|product| search.admits(product)));
        assert!(!page.description().is_empty());

        if let Some(photo) = page.photos().first() {
            let photo = site.photo(photo).await.unwrap();

            assert!(!photo.bytes().is_empty());
        }

        let _ = std::fs::remove_file(cookies);
    }
}
