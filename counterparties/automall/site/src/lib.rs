mod car;
mod stock;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::time::Instant;
use used_cars_actions::ad_page::AdPage;
use used_cars_actions::site::{AdPages, SiteError, Stock};
use used_cars_domain::ad::Ad;
use used_cars_domain::market::Market;
use web::Mismatch;
use web::client::{Api, Client, ClientError, Request, Response};
use web::limiter::Limiter;

pub const MARKET: Market = Market::new(
    "Automall",
    "automall.ae",
    "trim, warranty, km, year, price, fuel, engine, transmission, body, colour, regional specs, and its equipment",
);

const TOKEN_URL: &str = "https://www.automall.ae/bff/dx/guest-access-token";

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                          Chrome/131.0.0.0 Safari/537.36";

// far past the 13 pages it has, so a site that repeats itself still ends
const MOST_PAGES: usize = 100;

// a token is given up this long before the site says it runs out
const TOKEN_MARGIN: Duration = Duration::from_secs(60);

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

// what the site lets a visitor who isn't signed in read by
#[derive(Clone)]
struct Pass {
    token: String,
    expires_at: Instant,
}

#[derive(Deserialize)]
struct Guest {
    access_token: String,
    // seconds, written as text
    expires_in: String,
}

pub struct Site {
    api: Arc<dyn Api>,
    limiter: Limiter<Priority>,
    pass: Mutex<Option<Pass>>,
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
            pass: Mutex::new(None),
        }
    }

    // the pages move while they are read, so a car may come twice; the last page is the one that isn't full
    async fn stock(&self) -> Result<Vec<Ad>, Error> {
        let mut ads = BTreeMap::new();

        for page in 0..MOST_PAGES {
            let start = page * stock::PAGE_SIZE;
            let paging = format!("start-index={start}|no-of-records={}", stock::PAGE_SIZE);
            let response =
                self.get(stock::URL, &[("paging-info", &paging)], Priority::Walk).await?;

            if response.status() != 200 {
                return Err(Error::Answered {
                    url: stock::URL.to_owned(),
                    code: response.status(),
                });
            }

            let listed = stock::read(response.body(), stock::URL)?;
            let is_last = listed.is_last();

            ads.extend(listed.into_ads().into_iter().map(|ad| (ad.listing().clone(), ad)));

            if is_last {
                break;
            }
        }

        // a site with nothing to sell is one that is read wrong, and would empty the index
        if ads.is_empty() {
            return Err(Mismatch::new(stock::URL, "a single car for sale").into());
        }

        Ok(ads.into_values().collect())
    }

    async fn car(&self, ad: &Ad) -> Result<Option<AdPage>, Error> {
        let url = car::address(ad.listing());
        let response = self.get(&url, &[], Priority::Delivery).await?;

        match response.status() {
            200 => Ok(car::read(response.body(), &url, OffsetDateTime::now_utc())?),
            404 | 410 => Ok(None),
            code => Err(Error::Answered { url, code }),
        }
    }

    async fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        priority: Priority,
    ) -> Result<Response, Error> {
        let token = self.token(priority).await?;

        let request = Request::get(url)
            .with_header("user-agent", USER_AGENT)
            .with_header("accept", "application/json")
            .with_header("market", "automall_uae_en")
            .with_header("server-call", "Y")
            .with_header("authorization", &format!("Bearer {token}"));
        let request = headers.iter().fold(request, |request, (name, value)| {
            request.with_header(name, value)
        });

        let _turn = self.limiter.turn(priority).await;
        let response = self.api.send(request).await?;

        // a pass the site no longer takes is asked for anew the next time
        if response.status() == 401 {
            *self.pass.lock().await = None;
        }

        Ok(response)
    }

    // held while a new one is asked for, so those who come meanwhile wait for the same one
    async fn token(&self, priority: Priority) -> Result<String, Error> {
        let mut pass = self.pass.lock().await;

        if let Some(pass) = pass.as_ref().filter(|pass| Instant::now() < pass.expires_at) {
            return Ok(pass.token.clone());
        }

        let _turn = self.limiter.turn(priority).await;
        let request = Request::get(TOKEN_URL)
            .with_header("user-agent", USER_AGENT)
            .with_header("market", "automall_uae_en")
            .with_header("server-call", "Y");
        let response = self.api.send(request).await?;

        if response.status() != 200 {
            return Err(Error::Answered {
                url: TOKEN_URL.to_owned(),
                code: response.status(),
            });
        }

        let guest: Guest = serde_json::from_slice(response.body())
            .map_err(|error| Mismatch::new(TOKEN_URL, format!("a guest's token: {error}")))?;

        let seconds = guest.expires_in.parse::<u64>().map_err(|error| {
            Mismatch::new(
                TOKEN_URL,
                format!("a token that lives {}: {error}", guest.expires_in),
            )
        })?;

        let lives = Duration::from_secs(seconds).saturating_sub(TOKEN_MARGIN);
        *pass = Some(Pass {
            token: guest.access_token.clone(),
            expires_at: Instant::now() + lives,
        });

        Ok(guest.access_token)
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
