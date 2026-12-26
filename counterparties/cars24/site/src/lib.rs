mod car_page;
mod stock_page;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use time::OffsetDateTime;
use used_cars_actions::ad_page::AdPage;
use used_cars_actions::site::{AdPages, SiteError, Stock};
use used_cars_domain::ad::Ad;
use used_cars_domain::market::Market;
use web::Mismatch;
use web::client::{Api, Client, ClientError, Request, Response};
use web::limiter::Limiter;

pub const MARKET: Market = Market::new(
    "Cars24",
    "cars24.ae",
    "accidents, its own inspection's faults, service history, warranty, km, year, price, transmission, body, \
     colour, regional specs, and its equipment",
);

const STOCK_URL: &str = "https://www.cars24.ae/buy-used-cars-uae/";

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                          Chrome/131.0.0.0 Safari/537.36";

// far past the 63 pages it has, so a site that repeats itself still ends
const MOST_PAGES: u16 = 300;

// pages the counterparty asks for, the most pressing last: a delivery comes before a walk, whatever order they arrive in
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Walk,
    Delivery,
}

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
            at_once: 2,
            interval: Duration::from_millis(500),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(transparent)]
    Parsed(#[from] Mismatch),
    #[error("{url} answered with {code}")]
    Answered { url: String, code: u16 },
}

impl From<Error> for SiteError {
    fn from(error: Error) -> Self {
        match error {
            Error::Parsed(mismatch) => SiteError::Changed {
                site: MARKET.domain(),
                reason: mismatch.to_string(),
            },
            other @ (Error::Client(_) | Error::Answered { .. }) => SiteError::Unread {
                site: MARKET.domain(),
                reason: other.to_string(),
            },
        }
    }
}

pub struct Site {
    api: Arc<dyn Api>,
    limiter: Limiter<Priority>,
}

impl Site {
    pub fn new(config: Config) -> Self {
        let client = Arc::new(Client::new(config.timeout));

        Self::with_api(config, client)
    }

    pub fn with_api(config: Config, api: Arc<dyn Api>) -> Self {
        Self {
            api,
            limiter: Limiter::new(config.at_once, config.interval),
        }
    }

    // the pages move while they are read, so a car may come twice; past the last one the site says 410
    async fn stock(&self) -> Result<Vec<Ad>, Error> {
        let mut ads = BTreeMap::new();

        for page in 1..=MOST_PAGES {
            let url = format!("{STOCK_URL}?page={page}");
            let response = self.get(&url, Priority::Walk).await?;

            let listed = match response.status() {
                200 => stock_page::read(&String::from_utf8_lossy(response.body()), &url)?,
                404 | 410 => Vec::new(),
                code => return Err(Error::Answered { url, code }),
            };

            if listed.is_empty() {
                break;
            }

            ads.extend(listed.into_iter().map(|ad| (ad.listing().clone(), ad)));
        }

        // a site with nothing to sell is one that is read wrong, and would empty the index
        if ads.is_empty() {
            return Err(Mismatch::new(STOCK_URL, "a single car for sale").into());
        }

        Ok(ads.into_values().collect())
    }

    async fn car(&self, ad: &Ad) -> Result<Option<AdPage>, Error> {
        let response = self.get(ad.url(), Priority::Delivery).await?;

        match response.status() {
            200 => Ok(car_page::read(
                &String::from_utf8_lossy(response.body()),
                ad.url(),
                OffsetDateTime::now_utc(),
            )?),
            301 | 302 | 307 | 308 | 404 | 410 => Ok(None),
            code => Err(Error::Answered {
                url: ad.url().to_owned(),
                code,
            }),
        }
    }

    async fn get(&self, url: &str, priority: Priority) -> Result<Response, Error> {
        let _turn = self.limiter.turn(priority).await;
        let request = Request::get(url)
            .with_header("user-agent", USER_AGENT)
            .with_header("accept", "text/html,application/xhtml+xml")
            .with_header("accept-language", "en-US,en;q=0.9");

        Ok(self.api.send(request).await?)
    }
}

#[async_trait]
impl AdPages for Site {
    fn market(&self) -> Market {
        MARKET
    }

    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError> {
        Ok(self.car(ad).await?)
    }
}

#[async_trait]
impl Stock for Site {
    async fn ads(&self) -> Result<Vec<Ad>, SiteError> {
        Ok(self.stock().await?)
    }
}
