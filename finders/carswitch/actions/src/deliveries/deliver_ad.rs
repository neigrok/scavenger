use carswitch_domain::ad::Ad;
use carswitch_domain::delivery::{AdPage, DeliveryKey};
use carswitch_domain::query::CarQuery;
use finder::broker::{Broker, BrokerError, Envelope, File, OrderId, ReservationId};
use finder::reservations::Reservations;
use time::OffsetDateTime;

use crate::site::{Site, SiteError};

#[derive(Debug, thiserror::Error)]
pub enum DeliverError {
    #[error(transparent)]
    Site(#[from] SiteError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delivered {
    page: Option<Ad>,
    orders: Vec<OrderId>,
}

impl Delivered {
    pub fn new(page: Option<Ad>, orders: Vec<OrderId>) -> Self {
        Self { page, orders }
    }

    pub fn page(&self) -> Option<&Ad> {
        self.page.as_ref()
    }

    pub fn gone(&self) -> bool {
        self.page.is_none()
    }

    pub fn orders(&self) -> &[OrderId] {
        &self.orders
    }
}

pub struct DeliverAd<'a> {
    site: &'a dyn Site,
    broker: &'a dyn Broker,
    reservations: &'a Reservations,
}

impl<'a> DeliverAd<'a> {
    pub fn new(site: &'a dyn Site, broker: &'a dyn Broker, reservations: &'a Reservations) -> Self {
        Self {
            site,
            broker,
            reservations,
        }
    }

    pub async fn run(
        &self,
        ad: &Ad,
        orders: &[(OrderId, CarQuery)],
        now: OffsetDateTime,
    ) -> Result<Delivered, DeliverError> {
        let Some(page) = self.site.ad_page(ad).await? else {
            for (order, _) in orders {
                self.release_unfilled(ad, *order).await?;
            }

            return Ok(Delivered::new(None, Vec::new()));
        };

        let delivered_ad = page.ad().clone();
        let mut delivered = Vec::new();

        for (order, query) in orders {
            if !query.admits(&delivered_ad) {
                self.release_unfilled(ad, *order).await?;
                continue;
            }

            let reservation = ReservationId::new(*order, DeliveryKey::new(&delivered_ad).value());

            if self.reservations.holds(self.broker, *order, reservation).await? {
                continue;
            }

            match self.fill_slot(*order, reservation, &page, now).await {
                Ok(()) => {}
                Err(error) if error.closed_order() => continue,
                Err(error) => return Err(error.into()),
            }

            self.reservations.take(*order, reservation).await;
            delivered.push(*order);
        }

        Ok(Delivered::new(Some(delivered_ad), delivered))
    }

    async fn fill_slot(
        &self,
        order: OrderId,
        reservation: ReservationId,
        page: &AdPage,
        now: OffsetDateTime,
    ) -> Result<(), BrokerError> {
        let slot = self.broker.reserve(order, reservation).await?;

        let car = File::new(
            "car.jsonld",
            "application/ld+json",
            page.car().as_bytes().to_vec(),
        );
        let record = File::new(
            "record.json",
            "application/json",
            page.record().as_bytes().to_vec(),
        );

        self.broker.upload(order, slot, &car).await?;
        self.broker.upload(order, slot, &record).await?;

        let title = format!("{}, {}", page.name(), page.ad().price());
        let envelope = Envelope::new(now, &title)
            .with_url(page.url())
            .with_reference(&page.ad().listing().to_string())
            .with_role(car.name(), "body")
            .with_role(record.name(), "record");

        self.broker.ready(order, slot, &envelope).await
    }

    async fn release_unfilled(&self, ad: &Ad, order: OrderId) -> Result<(), BrokerError> {
        let reservation = ReservationId::new(order, DeliveryKey::new(ad).value());

        if !self.reservations.holds(self.broker, order, reservation).await? {
            return Ok(());
        }

        // a reservation reserved again answers with the slot that holds it
        let slot = match self.broker.reserve(order, reservation).await {
            Ok(slot) => slot,
            Err(error) if error.closed_order() => return Ok(()),
            Err(error) => return Err(error),
        };

        match self.broker.release(order, slot).await {
            Ok(()) => Ok(()),
            Err(error) if error.closed_order() => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use finder::broker::{Slot, SlotNumber, SlotState};
    use finder::testing::FakeBroker;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, ad, camry, order_id, page};

    fn now() -> OffsetDateTime {
        datetime!(2026-12-13 09:00 +04:00)
    }

    #[tokio::test]
    async fn an_ad_is_delivered_once_at_a_price_and_again_when_it_drops() {
        let site = FakeSite::new();
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let action = DeliverAd::new(&site, &broker, &reservations);
        let orders = [(order_id(1), camry(60000))];

        let listed = ad(1, 55000);
        site.pages.lock().unwrap().insert(listed.listing(), page(listed.clone()));

        let first = action.run(&listed, &orders, now()).await.unwrap();
        let again = action.run(&listed, &orders, now()).await.unwrap();

        let cheaper = ad(1, 54000);
        site.pages.lock().unwrap().insert(cheaper.listing(), page(cheaper.clone()));

        let dropped = action.run(&cheaper, &orders, now()).await.unwrap();

        assert_eq!(first.orders(), [order_id(1)]);
        assert_eq!(again.orders(), []);
        assert_eq!(dropped.orders(), [order_id(1)]);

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
                (2, "car.jsonld".to_owned()),
                (2, "record.json".to_owned()),
            ]
        );

        let envelope = |title: &str| {
            Envelope::new(now(), title)
                .with_url("https://carswitch.com/dubai/used-car/toyota/camry/2020/1")
                .with_reference("1")
                .with_role("car.jsonld", "body")
                .with_role("record.json", "record")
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
    async fn a_gone_ad_releases_the_slot_it_had() {
        let site = FakeSite::new();
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let listed = ad(1, 55000);
        let order = order_id(1);

        let reservation = ReservationId::new(order, DeliveryKey::new(&listed).value());
        broker.slots.lock().await.push((
            order,
            Slot::new(SlotNumber::new(4), reservation, SlotState::Ready),
        ));

        let delivered = DeliverAd::new(&site, &broker, &reservations)
            .run(&listed, &[(order, camry(60000))], now())
            .await
            .unwrap();

        assert!(delivered.gone());
        assert_eq!(*broker.releases.lock().await, [(order, SlotNumber::new(4))]);
    }

    #[tokio::test]
    async fn an_order_that_closed_mid_delivery_is_not_an_error() {
        let site = FakeSite::new();
        let broker = FakeBroker::refusing(BrokerError::NotActive { order: order_id(1) });
        let reservations = Reservations::new();
        let listed = ad(1, 55000);

        site.pages.lock().unwrap().insert(listed.listing(), page(listed.clone()));

        let delivered = DeliverAd::new(&site, &broker, &reservations)
            .run(&listed, &[(order_id(1), camry(60000))], now())
            .await
            .unwrap();

        assert_eq!(delivered.orders(), []);
    }
}
