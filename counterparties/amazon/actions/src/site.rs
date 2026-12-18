use amazon_domain::product::{Asin, Product, ProductPage};
use amazon_domain::search::Search;
use async_trait::async_trait;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    // an answer that didn't come: the network, a refusal, a challenge; asked for again later
    #[error("amazon.ae could not be read: {reason}")]
    Unread { reason: String },
    // an answer that came, but no longer reads as the client expects: Amazon changed it
    #[error("amazon.ae no longer reads as expected: {reason}")]
    Changed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    media_type: String,
    bytes: Vec<u8>,
}

impl Photo {
    pub fn new(media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            media_type: media_type.to_owned(),
            bytes,
        }
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

// amazon.ae, as the counterparty reads it. The counterparty decides what to ask for and when; the site only fetches and
// reads answers, and keeps its own pace. The counterparty waits for each call, so each one has to end: an answer that
// takes too long is Unread
#[async_trait]
pub trait Site: Send + Sync {
    // the first page of what the search lists, best fit first, as Amazon ranks it: without sponsored results,
    // and without products that have no price now. Amazon itself is asked to keep to the search's most price,
    // or dearer products would fill the page
    async fn search(&self, search: &Search) -> Result<Vec<Product>, SiteError>;

    // the product's own page as it stands now, or none when Amazon says it can't be bought now, or shows no page
    // of its own for it. A page that says neither a price nor that is Changed
    async fn product(&self, asin: &Asin) -> Result<Option<ProductPage>, SiteError>;

    // a photo that a product's page links to
    async fn photo(&self, url: &str) -> Result<Photo, SiteError>;
}
