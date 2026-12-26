use used_cars_actions::site::SiteError;
use used_cars_domain::catalogue::Catalogue;

use crate::site::Site;

pub struct ReadCatalogue<'a> {
    site: &'a dyn Site,
}

impl<'a> ReadCatalogue<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(&self) -> Result<Catalogue, SiteError> {
        self.site.catalogue().await
    }
}
