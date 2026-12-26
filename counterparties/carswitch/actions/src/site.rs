use async_trait::async_trait;
use carswitch_domain::listing::Listing;
use used_cars_actions::site::{AdPages, SiteError};
use used_cars_domain::ad::{Ad, ListingId};
use used_cars_domain::catalogue::{BodySlug, Catalogue};

#[async_trait]
pub trait Site: AdPages {
    async fn catalogue(&self) -> Result<Catalogue, SiteError>;

    async fn search(&self) -> Result<Listing, SiteError>;

    async fn latest(&self, page: u16) -> Result<Listing, SiteError>;

    async fn body(&self, body: &BodySlug, page: u16) -> Result<Listing, SiteError>;

    async fn find(&self, listing: &ListingId) -> Result<Option<Ad>, SiteError>;
}
