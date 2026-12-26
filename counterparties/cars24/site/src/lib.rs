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
    "trim, accidents, its own inspection's faults, service history, warranty, km, year, price, fuel, engine, \
     transmission, body, colour, regional specs, and its equipment",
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

        // a walk is over sixty pages long, so one that is slow once isn't let to lose the rest
        match self.api.send(request.clone()).await {
            Ok(response) => Ok(response),
            Err(ClientError::Unreachable { .. }) => Ok(self.api.send(request).await?),
            Err(error @ ClientError::Status { .. }) => Err(error.into()),
        }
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;

    struct StumblingApi {
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Api for StumblingApi {
        async fn send(&self, request: Request) -> Result<Response, ClientError> {
            let url = request.url().to_owned();
            let mut asked = self.asked.lock().unwrap();
            asked.push(url.clone());

            if asked.len() == 1 {
                return Err(ClientError::Unreachable {
                    url,
                    reason: "timeout".to_owned(),
                });
            }

            if url.ends_with("page=2") {
                return Ok(Response::new(410, "text/html", Vec::new()));
            }

            let card = json!({
                "appointmentId": "1000",
                "cdpBaseUrl": "https://www.cars24.ae/",
                "cdpRelativeUrl": "1000/",
                "make": "TOYOTA",
                "model": "COROLLA",
                "year": 2020,
                "odometer": { "value": 60000 },
                "listingPriceV2": { "value": 50000 }
            });
            let stream = json!([1, format!("7f:{card}\n")]);
            let html = format!("<script>self.__next_f.push({stream})</script>");

            Ok(Response::new(200, "text/html", html.into_bytes()))
        }
    }

    #[tokio::test]
    async fn a_walk_asks_a_silent_page_again_and_ends_past_the_last() {
        let api = Arc::new(StumblingApi {
            asked: Mutex::new(Vec::new()),
        });
        let config = Config {
            interval: Duration::ZERO,
            ..Config::default()
        };

        let ads = Site::with_api(config, api.clone()).ads().await.unwrap();

        let listings = ads.iter().map(|ad| ad.listing().to_string()).collect::<Vec<_>>();
        let asked = api.asked.lock().unwrap().clone();
        assert_eq!(listings, ["1000"]);
        assert_eq!(
            asked,
            [
                "https://www.cars24.ae/buy-used-cars-uae/?page=1",
                "https://www.cars24.ae/buy-used-cars-uae/?page=1",
                "https://www.cars24.ae/buy-used-cars-uae/?page=2"
            ]
        );
    }
}
