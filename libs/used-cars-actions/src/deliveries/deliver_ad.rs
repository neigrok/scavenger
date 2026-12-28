use counterparty::taking::broker::{BrokerError, Envelope, File, SlotNumber};
use counterparty::taking::courier::{self, Courier, Parcel};
use counterparty::taking::photos::PhotoSource;
use order_content::offer::OfferSheet;
use time::OffsetDateTime;
use used_cars_domain::ad::Ad;
use used_cars_domain::delivery::DeliveryKey;
use used_cars_domain::index::Refresh;
use used_cars_domain::query::CarQuery;

use crate::index::SharedIndex;
use crate::site::{AdPages, SiteError};

#[derive(Debug, thiserror::Error)]
pub enum DeliverError {
    #[error(transparent)]
    Site(#[from] SiteError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivered {
    Sent(SlotNumber),
    // the order holds the ad at this price already
    Held,
    // the ad is gone, or no longer passes
    Moot,
}

// hands an order an ad of the index as its own page shows it now, and tells the index what the page said. An ad listed as
// it was before is handed over as it was, its page unopened
pub struct DeliverAd<'a> {
    site: &'a dyn AdPages,
    photos: &'a dyn PhotoSource,
    index: &'a SharedIndex,
}

impl<'a> DeliverAd<'a> {
    pub fn new(site: &'a dyn AdPages, photos: &'a dyn PhotoSource, index: &'a SharedIndex) -> Self {
        Self {
            site,
            photos,
            index,
        }
    }

    pub async fn run(
        &self,
        query: &CarQuery,
        listed: &Ad,
        courier: &Courier<'_>,
        now: OffsetDateTime,
    ) -> Result<Delivered, DeliverError> {
        let market = self.site.market();

        if courier.holds(DeliveryKey::new(market, listed).value()) {
            return Ok(Delivered::Held);
        }

        let fingerprint = listed.fingerprint(market);
        let repeated =
            courier.repeat(DeliveryKey::new(market, listed).value(), &fingerprint, now).await?;
        if let Some(repeated) = repeated {
            return Ok(self.settled(repeated, listed, now));
        }

        let page = self.site.ad_page(listed).await?;

        self.index.apply(
            Refresh::Read {
                listing: listed.listing(),
                ad: page.as_ref().map(|page| page.ad()),
            },
            now,
        );

        let Some(page) = page else {
            return Ok(Delivered::Moot);
        };

        if !query.admits(page.ad()) {
            return Ok(Delivered::Moot);
        }

        let title = format!("{}, {}", page.name(), page.ad().price());
        let envelope = Envelope::new(now, &title)
            .with_url(page.ad().url())
            .with_reference(&page.ad().listing().to_string());

        let record = File::new(
            "record.json",
            "application/json",
            page.record().as_bytes().to_vec(),
        );
        let offer = File::new(
            OfferSheet::FILE,
            "application/json",
            page.offer().json().into_bytes(),
        );
        let schema = page.schema().map(|schema| {
            File::new(
                "car.jsonld",
                "application/ld+json",
                schema.as_bytes().to_vec(),
            )
        });

        let urls = page.photos().iter().map(String::as_str).collect::<Vec<_>>();
        let photos = courier.photos(&urls, self.photos).await?;

        let parcel = Parcel::new(envelope);
        let parcel = match schema {
            Some(schema) => parcel.with_file(schema, "body"),
            None => parcel,
        };
        let parcel = parcel
            .with_file(record, "record")
            .with_file(offer, OfferSheet::ROLE)
            .with_photos(&photos);

        // an order is asked by what the list shows, so only an ad its page shows alike is known by that. Short of a
        // photo, it is read again too
        let parcel = match photos.is_whole() && page.ad() == listed {
            true => parcel.with_fingerprint(fingerprint),
            false => parcel,
        };

        let delivered =
            courier.deliver(DeliveryKey::new(market, page.ad()).value(), &parcel).await?;

        Ok(self.settled(delivered, listed, now))
    }

    fn settled(
        &self,
        delivered: courier::Delivered,
        listed: &Ad,
        now: OffsetDateTime,
    ) -> Delivered {
        match delivered {
            courier::Delivered::Sent(slot) => {
                self.index.delivered(listed.listing(), now);

                Delivered::Sent(slot)
            }
            courier::Delivered::Held => Delivered::Held,
        }
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::{Album, FakeBroker};
    use counterparty_domain::fingerprint::Fingerprint;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakePages, ad, camry, market, order_id, page};

    #[tokio::test]
    async fn an_ad_is_delivered_once_at_a_price_and_again_when_it_drops() {
        let site = FakePages::new();
        let album = Album::new();
        let broker = FakeBroker::new();
        let index = SharedIndex::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let now = datetime!(2026-12-13 09:00 +04:00);
        let query = camry(60000);
        let action = DeliverAd::new(&site, &album, &index);

        let listed = ad(1, 55000);
        site.put(page(listed.clone()));

        let first = action.run(&query, &listed, &courier, now).await.unwrap();
        let again = action.run(&query, &listed, &courier, now).await.unwrap();

        let cheaper = ad(1, 54000);
        site.put(page(cheaper.clone()));

        let dropped = action.run(&query, &cheaper, &courier, now).await.unwrap();

        assert_eq!(
            [first, again, dropped],
            [
                Delivered::Sent(SlotNumber::new(1)),
                Delivered::Held,
                Delivered::Sent(SlotNumber::new(2)),
            ]
        );
        assert_eq!(
            index.snapshot().live().next().and_then(|live| live.delivered_at()),
            Some(now)
        );

        let uploads = broker
            .uploads
            .lock()
            .await
            .iter()
            .map(|(_, slot, file)| (slot.value(), file.name().to_owned()))
            .collect::<Vec<_>>();

        assert_eq!(
            uploads,
            [
                (1, "car.jsonld".to_owned()),
                (1, "record.json".to_owned()),
                (1, "offer.json".to_owned()),
                (2, "car.jsonld".to_owned()),
                (2, "record.json".to_owned()),
                (2, "offer.json".to_owned()),
            ]
        );

        let envelope = |title: &str, listed: &Ad| {
            Envelope::new(now, title)
                .with_url("https://carswitch.com/dubai/used-car/toyota/camry/2020/1")
                .with_reference("1")
                .with_role("car.jsonld", "body")
                .with_role("record.json", "record")
                .with_role("offer.json", "offer")
                .with_fingerprint(listed.fingerprint(market()))
        };

        assert_eq!(
            *broker.readies.lock().await,
            [
                (
                    order_id(1),
                    SlotNumber::new(1),
                    envelope("Toyota Camry 2020, 55,000 AED", &listed)
                ),
                (
                    order_id(1),
                    SlotNumber::new(2),
                    envelope("Toyota Camry 2020, 54,000 AED", &cheaper)
                ),
            ]
        );
    }

    #[tokio::test]
    async fn an_ad_listed_as_before_goes_to_the_next_order_unopened_if_its_page_agreed_with_the_list()
     {
        let site = FakePages::new();
        let album = Album::new();
        let broker = FakeBroker::new();
        let index = SharedIndex::new();
        let now = datetime!(2026-12-13 09:00 +04:00);
        let query = camry(60000);
        let action = DeliverAd::new(&site, &album, &index);

        let agreed = ad(1, 55000);
        let unlike = ad(2, 55000);
        site.put(page(agreed.clone()));
        site.put(page(unlike.clone().with_body(None)));

        let first_order = Courier::assigned(&broker, order_id(1)).await.unwrap();
        action.run(&query, &agreed, &first_order, now).await.unwrap();
        action.run(&query, &unlike, &first_order, now).await.unwrap();

        // no page opens any more, so what is delivered now is what was read before
        site.pages.lock().unwrap().clear();
        let next_order = Courier::assigned(&broker, order_id(2)).await.unwrap();
        let delivered = [
            action.run(&query, &agreed, &next_order, now).await.unwrap(),
            action.run(&query, &unlike, &next_order, now).await.unwrap(),
        ];

        assert_eq!(
            delivered,
            [Delivered::Sent(SlotNumber::new(1)), Delivered::Moot]
        );
    }

    #[tokio::test]
    async fn an_ad_goes_with_all_its_photos_and_is_read_again_while_one_is_missing() {
        let site = FakePages::new();
        let album = Album::new();
        let broker = FakeBroker::new();
        let index = SharedIndex::new();
        let now = datetime!(2026-12-13 09:00 +04:00);
        let action = DeliverAd::new(&site, &album, &index);

        let listed = ad(1, 55000);
        let photos = ["front.jpg", "gone.jpg", "back.jpg"].map(str::to_owned).to_vec();
        site.put(page(listed.clone()).with_photos(photos));

        for order in [1, 2] {
            let courier = Courier::assigned(&broker, order_id(order)).await.unwrap();
            action.run(&camry(60000), &listed, &courier, now).await.unwrap();
        }

        let readies = broker.readies.lock().await;
        let sent = readies
            .iter()
            .map(|(_, _, envelope)| (envelope.fingerprints(), envelope.fingerprint()))
            .collect::<Vec<_>>();
        let photos = [("photo-1.jpg", "front.jpg"), ("photo-2.jpg", "back.jpg")]
            .map(|(name, url)| (name.to_owned(), Fingerprint::photo(url)))
            .into();

        // the photos that read the first time aren't asked for again
        assert_eq!(sent, [(&photos, None), (&photos, None)]);
        assert_eq!(
            *album.asked.lock().await,
            ["front.jpg", "gone.jpg", "back.jpg", "gone.jpg"]
        );
    }

    #[tokio::test]
    async fn an_ad_gone_or_raised_past_the_order_since_is_not_delivered_and_the_index_learns_it() {
        let site = FakePages::new();
        let album = Album::new();
        let broker = FakeBroker::new();
        let index = SharedIndex::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let now = datetime!(2026-12-13 09:00 +04:00);
        let query = camry(60000);

        let gone = ad(1, 55000);
        let raised = ad(2, 55000);
        index.apply(Refresh::Walked(&[gone.clone(), raised.clone()]), now);
        site.put(page(ad(2, 65000)));

        let action = DeliverAd::new(&site, &album, &index);
        let delivered = [
            action.run(&query, &gone, &courier, now).await.unwrap(),
            action.run(&query, &raised, &courier, now).await.unwrap(),
        ];

        assert_eq!(delivered, [Delivered::Moot, Delivered::Moot]);
        assert!(broker.slots.lock().await.is_empty());
        assert_eq!(
            index.snapshot().ads().cloned().collect::<Vec<_>>(),
            [ad(2, 65000)]
        );
    }
}
