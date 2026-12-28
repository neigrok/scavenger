use std::collections::BTreeSet;

use async_trait::async_trait;
use counterparty::taking::courier::Courier;
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use counterparty::taking::photos::PhotoSource;
use counterparty_domain::roll::Roll;
use time::OffsetDateTime;
use tracing::{info, warn};
use used_cars_domain::query::CarQuery;

use crate::deliveries::{DeliverAd, DeliverError, Delivered};
use crate::index::SharedIndex;
use crate::site::{AdPages, SiteError};

// looks for an order in what the index has of the site, and again once the index has news
pub struct LookThroughIndex<'a> {
    site: &'a dyn AdPages,
    photos: &'a dyn PhotoSource,
    index: &'a SharedIndex,
}

impl<'a> LookThroughIndex<'a> {
    pub fn new(site: &'a dyn AdPages, photos: &'a dyn PhotoSource, index: &'a SharedIndex) -> Self {
        Self {
            site,
            photos,
            index,
        }
    }
}

#[async_trait]
impl Look<CarQuery, ()> for LookThroughIndex<'_> {
    async fn look(
        &self,
        order: &OpenOrder<CarQuery>,
        _seen: &mut (),
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        let id = order.id();
        let deliver = DeliverAd::new(self.site, self.photos, self.index);
        let mut ads_missed = 0;

        // listened to before the index is read, so what changes meanwhile is looked at next
        let news = self.index.news();
        let index = self.index.snapshot();

        let ads = index.ads().filter(|ad| order.query().admits(ad)).collect::<Vec<_>>();

        // the index holds all the site has for sale, so what it has for the order is all there is
        if order.order().is_recurring() {
            let refs = ads.iter().map(|ad| ad.listing().to_string()).collect::<BTreeSet<_>>();
            let roll = Roll::new(refs, true);

            courier.deliver_roll(&roll, OffsetDateTime::now_utc()).await?;
        }

        for ad in ads {
            let listing = ad.listing();
            let delivered =
                deliver.run(order.query(), ad, courier, OffsetDateTime::now_utc()).await;

            match delivered {
                Ok(Delivered::Sent(slot)) => info!(order = %id, %slot, ad = %listing, "delivered"),
                Ok(Delivered::Held | Delivered::Moot) => {}
                Err(DeliverError::Broker(error)) if error.closed_order() => {
                    return Err(error.into());
                }
                // a page that no longer parses won't parse at the next look either
                Err(DeliverError::Site(error @ SiteError::Changed { .. })) => {
                    warn!(%error, order = %id, ad = %listing, "the ad is passed over")
                }
                Err(error) => {
                    warn!(%error, order = %id, ad = %listing, "the delivery failed, and waits for the next look");
                    ads_missed += 1;
                }
            }
        }

        if ads_missed > 0 {
            return Err(LookError::new(&format!("ads missed: {ads_missed}")));
        }

        Ok(Again::OnNews(news))
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::{Album, FakeBroker};
    use time::macros::datetime;
    use used_cars_domain::index::Refresh;

    use super::*;
    use crate::testing::{FakePages, ad, camry, order, order_id, page};

    #[tokio::test]
    async fn an_order_gets_what_fits_it_once_and_waits_for_what_is_added_or_gets_cheaper() {
        let site = FakePages::new();
        let album = Album::new();
        let broker = FakeBroker::new();
        let shared = SharedIndex::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let now = datetime!(2026-12-13 09:00 +04:00);

        let open = OpenOrder::new(order(1, "60000"), camry(60000));
        let look = LookThroughIndex::new(&site, &album, &shared);
        let mut had_news = Vec::new();

        // one fits and one is too dear, then nothing changed, then the dear one drops, then the first one sells
        for listed in [
            vec![ad(1, 55000), ad(2, 65000)],
            vec![ad(1, 55000), ad(2, 65000)],
            vec![ad(1, 55000), ad(2, 59000)],
            vec![ad(2, 59000)],
        ] {
            let news = shared.news();

            for ad in &listed {
                site.put(page(ad.clone()));
            }
            shared.apply(Refresh::Walked(&listed), now);

            had_news.push(news.has_changed().unwrap());

            let again = look.look(&open, &mut (), &courier).await.unwrap();
            assert!(matches!(again, Again::OnNews(news) if !news.has_changed().unwrap()));
        }

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(had_news, [true, false, true, false]);
        assert_eq!(
            titles,
            [
                "Toyota Camry 2020, 55,000 AED",
                "Toyota Camry 2020, 59,000 AED"
            ]
        );
    }

    #[tokio::test]
    async fn an_order_asked_again_and_again_is_told_once_all_the_index_has_for_it() {
        let site = FakePages::new();
        let album = Album::new();
        let broker = FakeBroker::new();
        let shared = SharedIndex::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let now = datetime!(2026-12-13 09:00 +04:00);

        let open = OpenOrder::new(order(1, "60000").recurring(), camry(60000));
        let look = LookThroughIndex::new(&site, &album, &shared);

        // the second is too dear for the order
        let listed = [ad(1, 55000), ad(2, 65000)];
        for ad in &listed {
            site.put(page(ad.clone()));
        }
        shared.apply(Refresh::Walked(&listed), now);

        look.look(&open, &mut (), &courier).await.unwrap();
        look.look(&open, &mut (), &courier).await.unwrap();

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();
        assert_eq!(titles, ["Roll: 1 listing", "Toyota Camry 2020, 55,000 AED"]);
    }
}
