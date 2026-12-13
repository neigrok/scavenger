use async_trait::async_trait;
use carswitch_domain::ad::{Ad, ListingId};
use carswitch_domain::catalogue::{BodySlug, Catalogue};
use carswitch_domain::delivery::AdPage;
use carswitch_domain::index::Listing;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    #[error("carswitch.com could not be read: {reason}")]
    Unread { reason: String },
    #[error("carswitch.com no longer parses: {reason}")]
    Changed { reason: String },
}

#[async_trait]
pub trait Site: Send + Sync {
    async fn catalogue(&self) -> Result<Catalogue, SiteError>;

    async fn search(&self) -> Result<Listing, SiteError>;

    async fn latest(&self, page: u16) -> Result<Listing, SiteError>;

    async fn body(&self, body: &BodySlug, page: u16) -> Result<Listing, SiteError>;

    async fn find(&self, listing: ListingId) -> Result<Option<Ad>, SiteError>;

    async fn ad_page(&self, ad: &Ad) -> Result<Option<AdPage>, SiteError>;
}
