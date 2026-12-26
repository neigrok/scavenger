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
use web::agreed_access::{AccessError, AgreedAccess};
use web::client::Response;
use web::impersonating::{Client, Config, Profile};
use web::limiter::Limiter;

mod ad_page;
mod stock_page;

pub const MARKET: Market = Market::new(
    "YallaMotor",
    "yallamotor.com",
    "trim, km, year, price, fuel, engine, transmission, body, colour, regional specs, accident and service history, \
     warranty, features, and the seller's own words",
);

const STOCK_URL: &str = "https://uae.yallamotor.com/used-cars";

// pages the counterparty asks for, the most pressing last: a delivery comes before a walk, whatever order they arrive in
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Walk,
    Delivery,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Access(#[from] AccessError),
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
            other @ (Error::Access(_) | Error::Answered { .. }) => SiteError::Unread {
                site: MARKET.domain(),
                reason: other.to_string(),
            },
        }
    }
}

pub struct Site {
    access: AgreedAccess,
    limiter: Limiter<Priority>,
}

impl Site {
    // the headers yallamotor.com agreed to know us by, presented as Chrome: the site challenges a plain client, and
    // lets Chrome's TLS, HTTP/2 settings and headers through
    pub fn new(headers: Vec<(String, String)>) -> Result<Self, SiteError> {
        let client = Client::new(Config {
            profile: Profile::Chrome131,
            timeout: Duration::from_secs(30),
            proxy: None,
        })
        .map_err(|error| SiteError::Unread {
            site: MARKET.domain(),
            reason: error.to_string(),
        })?;

        Ok(Self {
            access: AgreedAccess::new(Arc::new(client), headers),
            limiter: Limiter::new(1, Duration::from_secs(1)),
        })
    }

    // the first page of the stock as it came, to see whether the site lets us in
    pub async fn sample(&self) -> Result<String, SiteError> {
        let response = self.found(STOCK_URL, Priority::Delivery).await?;

        Ok(String::from_utf8_lossy(response.body()).into_owned())
    }

    // the pages move while they are read, so a car may come twice
    async fn stock(&self) -> Result<Vec<Ad>, Error> {
        let mut ads = BTreeMap::new();
        let mut page = 1;
        let mut last_page = 1;

        while page <= last_page {
            let url = format!("{STOCK_URL}?page={page}");
            let response = self.found(&url, Priority::Walk).await?;

            let listed = stock_page::read(&String::from_utf8_lossy(response.body()), &url)?;
            last_page = last_page.max(listed.last_page());
            page += 1;

            ads.extend(listed.into_ads().into_iter().map(|ad| (ad.listing().clone(), ad)));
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
            200 => Ok(ad_page::read(
                &String::from_utf8_lossy(response.body()),
                ad,
                OffsetDateTime::now_utc(),
            )?),
            301 | 302 | 307 | 308 | 404 | 410 => Ok(None),
            code => Err(Error::Answered {
                url: ad.url().to_owned(),
                code,
            }),
        }
    }

    async fn found(&self, url: &str, priority: Priority) -> Result<Response, Error> {
        let response = self.get(url, priority).await?;

        match response.status() {
            200 => Ok(response),
            code => Err(Error::Answered {
                url: url.to_owned(),
                code,
            }),
        }
    }

    async fn get(&self, url: &str, priority: Priority) -> Result<Response, Error> {
        let _turn = self.limiter.turn(priority).await;

        Ok(self.access.get(url).await?)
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
    use super::*;

    #[tokio::test]
    #[ignore = "reads yallamotor.com"]
    async fn the_live_site_reads_a_page_of_stock_and_the_first_cars_page() {
        let site = Site::new(Vec::new()).unwrap();
        let url = format!("{STOCK_URL}?page=1");

        let page = site.sample().await.unwrap();
        let listed = stock_page::read(&page, &url).unwrap();
        let first = listed.into_ads().into_iter().next().expect("a car");

        assert!(first.price().amount() > 0);

        let car = site.car(&first).await.unwrap().expect("a car's page");

        assert_eq!(car.ad().listing(), first.listing());
    }
}
