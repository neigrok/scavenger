use async_trait::async_trait;
use used_cars_domain::ad::Ad;
use used_cars_domain::market::Market;

use crate::ad_page::AdPage;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    #[error("{site} could not be read: {reason}")]
    Unread { site: &'static str, reason: String },
    #[error("{site} no longer parses: {reason}")]
    Changed { site: &'static str, reason: String },
}

// a site that sells cars, each on a page of its own
#[async_trait]
pub trait AdPages: Send + Sync {
    fn market(&self) -> Market;

    // none once the car is no longer for sale
    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError>;
}

// a site small enough to be read whole each time: all it has for sale now
#[async_trait]
pub trait Stock: AdPages {
    async fn ads(&self) -> Result<Vec<Ad>, SiteError>;
}
