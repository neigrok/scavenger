use carswitch_domain::heat::HeatRules;
use time::OffsetDateTime;
use tracing::warn;
use used_cars_domain::ad::{Ad, ListingId};
use used_cars_domain::index::Index;
use used_cars_domain::query::CarQuery;

use used_cars_actions::site::SiteError;

use crate::site::Site;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotRead {
    listing: ListingId,
    ad: Option<Ad>,
}

impl HotRead {
    pub fn new(listing: ListingId, ad: Option<Ad>) -> Self {
        Self { listing, ad }
    }

    pub fn listing(&self) -> &ListingId {
        &self.listing
    }

    pub fn ad(&self) -> Option<&Ad> {
        self.ad.as_ref()
    }
}

// reads again each hot ad that is due. One whose page doesn't parse keeps no other from being read; a site that
// doesn't answer is left alone until the next refresh. Either way, an ad that wasn't read is still due then
pub struct RefreshHotAds<'a> {
    site: &'a dyn Site,
    index: &'a Index,
    rules: &'a HeatRules,
}

impl<'a> RefreshHotAds<'a> {
    pub fn new(site: &'a dyn Site, index: &'a Index, rules: &'a HeatRules) -> Self {
        Self { site, index, rules }
    }

    pub async fn run(&self, wanted: &[&CarQuery], now: OffsetDateTime) -> Vec<HotRead> {
        let tolerance = self.rules.near_miss_tolerance();
        let mut reads = Vec::new();

        for live in self.index.live() {
            let ad = live.ad();

            let near_miss = tolerance.is_some_and(|tolerance| {
                wanted.iter().any(|query| query.misses_only_on_price(ad, tolerance))
            });

            let heat = self.rules.heat(live.delivered_at(), near_miss, now);

            if !self.rules.due(heat, live.read_at(), now) {
                continue;
            }

            let read = async {
                if let Some(found) = self.site.find(ad.listing()).await? {
                    return Ok(Some(found));
                }

                // an ad the search no longer finds is gone only once its own page agrees
                let page = self.site.ad_page(ad).await?;

                Ok(page.map(|page| page.ad().clone()))
            }
            .await;

            match read {
                Ok(found) => reads.push(HotRead::new(ad.listing().clone(), found)),
                Err(error @ SiteError::Changed { .. }) => {
                    warn!(%error, ad = %ad.listing(), "a hot ad can't be read");
                }
                Err(error @ SiteError::Unread { .. }) => {
                    warn!(%error, ad = %ad.listing(), "carswitch.com doesn't answer, so the hot ads wait");
                    break;
                }
            }
        }

        reads
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use time::macros::datetime;
    use used_cars_domain::index::{Index, Refresh};

    use super::*;
    use crate::testing::FakeSite;
    use used_cars_actions::testing::{ad, camry, page};

    #[tokio::test]
    async fn an_ad_read_a_moment_ago_is_not_due_but_a_near_miss_is() {
        let site = FakeSite::new();
        let listed = ad(1, 55000);
        let now = datetime!(2026-12-13 09:00 +04:00);

        site.found.lock().unwrap().insert(listed.listing().clone(), Some(listed.clone()));

        let mut index = Index::new();
        index.apply(Refresh::Walked(std::slice::from_ref(&listed)), now);

        let rules = HeatRules::default();
        let action = RefreshHotAds::new(&site, &index, &rules);
        let wanted = camry(50000);

        let quiet = action.run(&[&wanted], now).await;
        let hot = action.run(&[&wanted], now + Duration::hours(2)).await;

        assert_eq!(quiet, []);
        assert_eq!(hot, [HotRead::new(listed.listing().clone(), Some(listed))]);
    }

    #[tokio::test]
    async fn an_ad_is_gone_once_its_page_agrees_and_one_unreadable_keeps_no_other_from_being_read()
    {
        let site = FakeSite::new();
        let now = datetime!(2026-12-13 09:00 +04:00);

        let unreadable = ad(1, 55000);
        let sold = ad(2, 55000);
        let unlisted = ad(3, 55000);
        let cheaper = ad(4, 55000);

        let mut index = Index::new();
        index.apply(
            Refresh::Walked(&[
                unreadable.clone(),
                sold.clone(),
                unlisted.clone(),
                cheaper.clone(),
            ]),
            now,
        );

        site.unreadable.lock().unwrap().insert(unreadable.listing().clone());
        site.pages.lock().unwrap().insert(unlisted.listing().clone(), page(unlisted.clone()));
        site.found.lock().unwrap().insert(cheaper.listing().clone(), Some(ad(4, 52000)));

        let rules = HeatRules::default();
        let reads = RefreshHotAds::new(&site, &index, &rules)
            .run(&[&camry(50000)], now + Duration::hours(2))
            .await;

        assert_eq!(
            reads,
            [
                HotRead::new(sold.listing().clone(), None),
                HotRead::new(unlisted.listing().clone(), Some(unlisted)),
                HotRead::new(cheaper.listing().clone(), Some(ad(4, 52000))),
            ]
        );
    }
}
