use counterparty::taking::broker::{BrokerError, Envelope, File, SlotNumber};
use counterparty::taking::courier::{self, Courier, Parcel};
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

// hands an order an ad of the index as its own page shows it now, and tells the index what the page said
pub struct DeliverAd<'a> {
    site: &'a dyn AdPages,
    index: &'a SharedIndex,
}

impl<'a> DeliverAd<'a> {
    pub fn new(site: &'a dyn AdPages, index: &'a SharedIndex) -> Self {
        Self { site, index }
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

        let parcel = Parcel::new(envelope);
        let parcel = match schema {
            Some(schema) => parcel.with_file(schema, "body"),
            None => parcel,
        };
        let parcel = parcel.with_file(record, "record").with_file(offer, OfferSheet::ROLE);

        match courier.deliver(DeliveryKey::new(market, page.ad()).value(), &parcel).await? {
            courier::Delivered::Sent(slot) => {
                self.index.delivered(listed.listing(), now);

                Ok(Delivered::Sent(slot))
            }
            courier::Delivered::Held => Ok(Delivered::Held),
        }
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::FakeBroker;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakePages, ad, camry, order_id, page};

    #[tokio::test]
    async fn an_ad_is_delivered_once_at_a_price_and_again_when_it_drops() {
        let site = FakePages::new();
        let broker = FakeBroker::new();
        let index = SharedIndex::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let now = datetime!(2026-12-13 09:00 +04:00);
        let query = camry(60000);
        let action = DeliverAd::new(&site, &index);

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

        let envelope = |title: &str| {
            Envelope::new(now, title)
                .with_url("https://carswitch.com/dubai/used-car/toyota/camry/2020/1")
                .with_reference("1")
                .with_role("car.jsonld", "body")
                .with_role("record.json", "record")
                .with_role("offer.json", "offer")
        };

        assert_eq!(
            *broker.readies.lock().await,
            [
                (
                    order_id(1),
                    SlotNumber::new(1),
                    envelope("Toyota Camry 2020, 55,000 AED")
                ),
                (
                    order_id(1),
                    SlotNumber::new(2),
                    envelope("Toyota Camry 2020, 54,000 AED")
                ),
            ]
        );
    }

    #[tokio::test]
    async fn an_ad_gone_or_raised_past_the_order_since_is_not_delivered_and_the_index_learns_it() {
        let site = FakePages::new();
        let broker = FakeBroker::new();
        let index = SharedIndex::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let now = datetime!(2026-12-13 09:00 +04:00);
        let query = camry(60000);

        let gone = ad(1, 55000);
        let raised = ad(2, 55000);
        index.apply(Refresh::Walked(&[gone.clone(), raised.clone()]), now);
        site.put(page(ad(2, 65000)));

        let action = DeliverAd::new(&site, &index);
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
