use async_trait::async_trait;
use dubizzle_domain::listing::{Listing, ListingPage};
use dubizzle_domain::search::{Search, Section};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    // a page that didn't come: the network, a refusal, a challenge; asked again later
    #[error("dubizzle.com could not be read: {reason}")]
    Unread { reason: String },
    // a page that came, but no longer reads as the client expects: Dubizzle changed it
    #[error("dubizzle.com no longer reads as expected: {reason}")]
    Changed { reason: String },
}

// one page of a search's results, newest first, and how many the search lists in all
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    listings: Vec<Listing>,
    last: bool,
    lists: usize,
}

impl Found {
    // last: no page comes after this one
    pub fn new(listings: Vec<Listing>, last: bool) -> Self {
        let lists = listings.len();

        Self {
            listings,
            last,
            lists,
        }
    }

    pub fn with_lists(self, lists: usize) -> Self {
        Self { lists, ..self }
    }

    pub fn listings(&self) -> &[Listing] {
        &self.listings
    }

    pub fn is_last(&self) -> bool {
        self.last
    }

    pub fn lists(&self) -> usize {
        self.lists
    }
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

// dubizzle.com, as the counterparty reads it. The counterparty decides what to search and when; the site only fetches
// and reads pages, and keeps its own pace
#[async_trait]
pub trait Site: Send + Sync {
    // a page of what the search lists, newest first: pages count from 1, and the last one says so
    async fn search(&self, search: &Search, page: u32) -> Result<Found, SiteError>;

    // the same, as many to a page as Dubizzle serves, each listing with its particulars: what a market is read from
    async fn all_listed(&self, search: &Search, page: u32) -> Result<Found, SiteError>;

    // the listing's own page as it stands now, in the section its search found it in, or none once Dubizzle
    // took it down
    async fn listing(
        &self,
        section: Section,
        listing: &Listing,
    ) -> Result<Option<ListingPage>, SiteError>;

    // a photo that a listing's page links to
    async fn photo(&self, url: &str) -> Result<Photo, SiteError>;
}
