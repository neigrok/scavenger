use carswitch_domain::ad::{Ad, ListingId};
use carswitch_domain::heat::HeatRules;
use carswitch_domain::index::Index;
use carswitch_domain::query::CarQuery;
use finder::broker::OrderId;
use time::OffsetDateTime;

use crate::site::{Site, SiteError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotRead {
    listing: ListingId,
    ad: Option<Ad>,
}

impl HotRead {
    pub fn new(listing: ListingId, ad: Option<Ad>) -> Self {
        Self { listing, ad }
    }

    pub fn listing(&self) -> ListingId {
        self.listing
    }

    pub fn ad(&self) -> Option<&Ad> {
        self.ad.as_ref()
    }
}

pub struct RefreshHotAds<'a> {
    site: &'a dyn Site,
    index: &'a Index,
    rules: &'a HeatRules,
}

impl<'a> RefreshHotAds<'a> {
    pub fn new(site: &'a dyn Site, index: &'a Index, rules: &'a HeatRules) -> Self {
        Self { site, index, rules }
    }

    pub async fn run(
        &self,
        orders: &[(OrderId, CarQuery)],
        now: OffsetDateTime,
    ) -> Result<Vec<HotRead>, SiteError> {
        let tolerance = self.rules.near_miss_tolerance();
        let mut reads = Vec::new();

        for live in self.index.live() {
            let ad = live.ad();

            let near_miss = tolerance.is_some_and(|tolerance| {
                orders.iter().any(|(_, query)| query.misses_only_on_price(ad, tolerance))
            });

            let heat = self.rules.heat(live.delivered_at(), near_miss, now);

            if !self.rules.due(heat, live.read_at(), now) {
                continue;
            }

            reads.push(HotRead::new(
                ad.listing(),
                self.site.find(ad.listing()).await?,
            ));
        }

        Ok(reads)
    }
}

#[cfg(test)]
mod tests {
    use carswitch_domain::index::{Index, Refresh};
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, ad, camry, order_id};

    fn now() -> OffsetDateTime {
        datetime!(2026-12-13 09:00 +04:00)
    }

    #[tokio::test]
    async fn an_ad_read_a_moment_ago_is_not_due_but_a_near_miss_is() {
        let site = FakeSite::new();
        let listed = ad(1, 55000);

        site.found.lock().unwrap().insert(listed.listing(), Some(listed.clone()));

        let mut index = Index::new();
        index.apply(Refresh::Walked(&[listed]), now());

        let rules = HeatRules::default();
        let action = RefreshHotAds::new(&site, &index, &rules);
        let orders = [(order_id(1), camry(50000))];

        let quiet = action.run(&orders, now()).await.unwrap();
        assert!(quiet.is_empty());

        let hot = action.run(&orders, now() + time::Duration::hours(2)).await.unwrap();

        assert_eq!(hot.len(), 1);
        assert!(hot[0].ad().is_some());
    }
}
