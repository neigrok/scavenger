use used_cars_domain::ad::Ad;
use used_cars_domain::index::Index;

use used_cars_actions::site::SiteError;

use crate::site::Site;

const MOST_PAGES: u16 = 20;

pub struct CheckLatest<'a> {
    site: &'a dyn Site,
}

impl<'a> CheckLatest<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(&self, index: &Index) -> Result<Vec<Ad>, SiteError> {
        let mut found = Vec::new();
        let mut page = 1;

        loop {
            let listed = self.site.latest(page).await?;

            let unknown =
                listed.ads().iter().filter(|ad| index.find(ad.listing()).is_none()).count();

            found.extend(listed.ads().iter().cloned());

            let last = listed.last_page().unwrap_or(page);

            if unknown == 0 || page >= last || page >= MOST_PAGES {
                return Ok(found);
            }

            page += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use carswitch_domain::listing::Listing;
    use time::macros::datetime;
    use used_cars_actions::testing::ad;
    use used_cars_domain::index::{Index, Refresh};

    use super::*;
    use crate::testing::FakeSite;

    fn now() -> time::OffsetDateTime {
        datetime!(2026-12-13 09:00 +04:00)
    }

    #[tokio::test]
    async fn the_latest_stops_at_a_page_that_holds_nothing_new() {
        let site = FakeSite::new();
        let mut index = Index::new();
        index.apply(Refresh::Walked(&[ad(3, 1000)]), now());

        site.latest.lock().unwrap().push(Listing::new(
            vec![ad(1, 1000), ad(2, 1000)],
            Some(3),
            None,
        ));
        site.latest.lock().unwrap().push(Listing::new(vec![ad(3, 1000)], Some(3), None));
        site.latest.lock().unwrap().push(Listing::new(vec![ad(4, 1000)], Some(3), None));

        let found = CheckLatest::new(&site).run(&index).await.unwrap();

        assert_eq!(found.len(), 3);
    }

    #[tokio::test]
    async fn an_empty_first_page_reads_no_more() {
        let site = FakeSite::new();
        site.latest.lock().unwrap().push(Listing::new(Vec::new(), Some(3), None));

        let found = CheckLatest::new(&site).run(&Index::new()).await.unwrap();

        assert!(found.is_empty());
    }
}
