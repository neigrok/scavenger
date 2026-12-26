use std::collections::BTreeMap;

use used_cars_domain::ad::Ad;
use used_cars_domain::catalogue::BodySlug;

use used_cars_actions::site::SiteError;

use crate::site::Site;

const MOST_PAGES: u16 = 500;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walked {
    ads: Vec<Ad>,
    stated: Option<u32>,
}

impl Walked {
    pub fn new(ads: Vec<Ad>, stated: Option<u32>) -> Self {
        Self { ads, stated }
    }

    pub fn ads(&self) -> &[Ad] {
        &self.ads
    }

    pub fn stated(&self) -> Option<u32> {
        self.stated
    }
}

pub struct WalkSite<'a> {
    site: &'a dyn Site,
}

impl<'a> WalkSite<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(&self, bodies: &BTreeMap<BodySlug, String>) -> Result<Walked, SiteError> {
        let mut ads = Vec::new();

        for body in bodies.keys() {
            let mut page = 1;

            loop {
                let listed = self.site.body(body, page).await?;
                ads.extend(listed.ads().iter().cloned());

                let last = listed.last_page().unwrap_or(page);

                if page >= last || page >= MOST_PAGES || listed.ads().is_empty() {
                    break;
                }

                page += 1;
            }
        }

        let stated = self.site.search().await?.total();

        Ok(Walked::new(ads, stated))
    }
}
