use async_trait::async_trait;
use dubizzle_actions::site::{Found, Photo, Site, SiteError};
use dubizzle_domain::listing::{Listing, ListingPage};
use dubizzle_domain::search::Search;

// the client: dubizzle.com's pages, fetched and read into the domain
#[derive(Default)]
pub struct DubizzleSite;

impl DubizzleSite {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Site for DubizzleSite {
    async fn search(&self, _search: &Search, _page: u32) -> Result<Found, SiteError> {
        todo!("the listings Dubizzle shows for the search on this page, newest first")
    }

    async fn listing(&self, _listing: &Listing) -> Result<Option<ListingPage>, SiteError> {
        todo!("the listing's own page, or None once it is gone")
    }

    async fn photo(&self, _url: &str) -> Result<Photo, SiteError> {
        todo!("the photo's bytes and media type")
    }
}
