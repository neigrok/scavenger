use async_trait::async_trait;
use counterparty::taking::photos::PhotoSource;
use noon_domain::product::{Product, ProductPage, Sku};
use noon_domain::search::Search;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    // an answer that didn't come: the network, a refusal, a challenge; asked for again later
    #[error("noon.com could not be read: {reason}")]
    Unread { reason: String },
    // an answer that came, but no longer reads as the client expects: noon changed it
    #[error("noon.com no longer reads as expected: {reason}")]
    Changed { reason: String },
}

// noon.com, as the counterparty reads it. The counterparty decides what to ask for and when; the site only fetches and
// reads answers, and keeps its own pace. The counterparty waits for each call, so each one has to end: an answer that
// takes too long is Unread
#[async_trait]
pub trait Site: PhotoSource {
    // the first page of what the search lists, best fit first, as noon ranks it: without products that can't be
    // bought now, and without products that have no price. noon itself is asked to keep to the search's most
    // price, or dearer products would fill the page
    async fn search(&self, search: &Search) -> Result<Vec<Product>, SiteError>;

    // the product's own answer as it stands now, with the offers that can be bought, or None when noon says it
    // has no such product. An offer with no price is Changed
    async fn product(&self, sku: &Sku) -> Result<Option<ProductPage>, SiteError>;
}
