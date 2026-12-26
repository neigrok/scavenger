use std::sync::Arc;
use std::time::Duration;

use used_cars_actions::site::SiteError;
use used_cars_domain::market::Market;
use web::agreed_access::AgreedAccess;
use web::client::Client;

// what its ads show is a guess until one has been read
pub const MARKET: Market = Market::new(
    "YallaMotor",
    "yallamotor.com",
    "km, year, price, transmission, body, and regional specs",
);

const STOCK_URL: &str = "https://uae.yallamotor.com/used-cars/search";

// the site has shown us nothing but a challenge, so there is no parser yet: it is written from the first sample, as a
// `Stock`, the way counterparties/dubicars/site is
pub struct Site {
    access: AgreedAccess,
}

impl Site {
    // the headers yallamotor.com agreed to know us by
    pub fn new(headers: Vec<(String, String)>) -> Self {
        let client = Arc::new(Client::new(Duration::from_secs(30)));

        Self {
            access: AgreedAccess::new(client, headers),
        }
    }

    pub async fn sample(&self) -> Result<String, SiteError> {
        let unread = |reason: String| SiteError::Unread {
            site: MARKET.domain(),
            reason,
        };

        let response =
            self.access.get(STOCK_URL).await.map_err(|error| unread(error.to_string()))?;

        match response.status() {
            200 => Ok(String::from_utf8_lossy(response.body()).into_owned()),
            code => Err(unread(format!("{STOCK_URL} answered with {code}"))),
        }
    }
}
