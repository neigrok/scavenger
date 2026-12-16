use amazon_domain::product::Product;
use amazon_domain::search::Search;
use amazon_domain::told::Told;
use finder::broker::{Broker, BrokerError, Envelope, File, OrderId, ReservationId, SlotNumber};
use finder::reservations::Reservations;
use serde_json::json;
use time::OffsetDateTime;
use tracing::warn;

use crate::site::{Site, SiteError};

// a delivery carries this many photos at most: the record lists them all
const PHOTOS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum DeliverProductError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Site(#[from] SiteError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivered {
    Sent(SlotNumber),
    // it is no news to the order
    Known,
    // its page doesn't offer it now, or only past the search's price
    NotOffered,
    OrderEnded,
}

// hands an order a product the search says is news, as the product's page shows it now: its record, and its
// first photos. The search's price is the cheap signal that decides whether the page is read at all; once read,
// the page's price is what the order is told, and what has to be news
pub struct DeliverProduct<'a> {
    broker: &'a dyn Broker,
    reservations: &'a Reservations,
    site: &'a dyn Site,
}

impl<'a> DeliverProduct<'a> {
    pub fn new(broker: &'a dyn Broker, reservations: &'a Reservations, site: &'a dyn Site) -> Self {
        Self {
            broker,
            reservations,
            site,
        }
    }

    pub async fn run(
        &self,
        order: OrderId,
        search: &Search,
        listed: &Product,
        told: &mut Told,
        now: OffsetDateTime,
    ) -> Result<Delivered, DeliverProductError> {
        if !told.is_news(listed) {
            return Ok(Delivered::Known);
        }

        // the broker remembers what a finder that restarted doesn't, and saves it the page
        let told_before = ReservationId::new(order, &listed.item());

        if self.reservations.holds(self.broker, order, told_before).await? {
            told.tell(listed);

            return Ok(Delivered::Known);
        }

        let Some(page) = self.site.product(listed.asin()).await? else {
            return Ok(Delivered::NotOffered);
        };

        let shown = page.product(listed.asin());

        if !search.admits(&shown) {
            return Ok(Delivered::NotOffered);
        }

        if !told.is_news(&shown) {
            return Ok(Delivered::Known);
        }

        let reservation = ReservationId::new(order, &shown.item());

        if self.reservations.holds(self.broker, order, reservation).await? {
            told.tell(&shown);

            return Ok(Delivered::Known);
        }

        let record = json!({
            "asin": shown.asin().as_str(),
            "title": shown.title(),
            "price": { "amount": shown.price().amount(), "currency": "AED" },
            "url": shown.asin().url(),
            "description": page.description(),
            "details": page.details(),
            "photos": page.photos(),
        });

        let mut files = vec![File::new(
            "product.json",
            "application/json",
            record.to_string().into_bytes(),
        )];
        let mut envelope = Envelope::new(now, &shown.headline())
            .with_url(&shown.asin().url())
            .with_reference(shown.asin().as_str())
            .with_role("product.json", "record");

        for url in page.photos().iter().take(PHOTOS) {
            let photo = match self.site.photo(url).await {
                Ok(photo) => photo,
                // a product is worth telling without one of its photos
                Err(error) => {
                    warn!(%error, url, "the photo can't be read, so the product goes without it");
                    continue;
                }
            };
            let extension = match photo.media_type() {
                "image/png" => "png",
                "image/webp" => "webp",
                _ => "jpg",
            };
            // the record is the first file
            let name = format!("photo-{}.{extension}", files.len());

            files.push(File::new(&name, photo.media_type(), photo.bytes().to_vec()));
            envelope = envelope.with_role(&name, "photo");
        }

        let posted = async {
            let slot = self.broker.reserve(order, reservation).await?;

            for file in &files {
                self.broker.upload(order, slot, file).await?;
            }

            self.broker.ready(order, slot, &envelope).await?;

            Ok(Delivered::Sent(slot))
        }
        .await;

        let delivered = match posted {
            Ok(sent) => sent,
            // its slot was made ready before, and only the broker's answer was lost
            Err(BrokerError::SlotClosed { .. }) => Delivered::Known,
            Err(BrokerError::NotActive { .. }) => return Ok(Delivered::OrderEnded),
            Err(error) => return Err(error.into()),
        };

        self.reservations.take(order, reservation).await;
        told.tell(&shown);

        Ok(delivered)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use amazon_domain::price::Aed;
    use amazon_domain::product::ProductPage;
    use finder::testing::FakeBroker;
    use serde_json::Value;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, lamp, order_id};

    #[tokio::test]
    async fn a_product_goes_as_its_page_shows_it_with_its_first_four_photos_that_read() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let lamps = Search::new("floor lamp", Some(Aed::new(200, 0)));
        let listed = lamp("B000000001", 150);
        let now = datetime!(2026-12-16 12:00 UTC);

        site.show(
            listed.asin(),
            ProductPage::new(
                "Big white floor lamp",
                Aed::new(149, 95),
                "A lamp that stands on the floor.",
                BTreeMap::from([("Sold by".to_owned(), "John Doe Lamps".to_owned())]),
                ["1.jpg", "gone.jpg", "3.jpg", "4.jpg", "5.jpg"]
                    .map(|photo| format!("https://images.example.com/{photo}"))
                    .to_vec(),
            ),
        )
        .await;

        let delivered = DeliverProduct::new(&broker, &reservations, &site)
            .run(order_id(1), &lamps, &listed, &mut Told::new(), now)
            .await
            .unwrap();

        let uploads = broker.uploads.lock().await;
        let photos = uploads[1..]
            .iter()
            .map(|(_, _, file)| (file.name(), String::from_utf8_lossy(file.bytes())))
            .collect::<Vec<_>>();
        let record: Value = serde_json::from_slice(uploads[0].2.bytes()).unwrap();
        let envelope = Envelope::new(now, "Big white floor lamp, 149.95 AED")
            .with_url("https://www.amazon.ae/dp/B000000001")
            .with_reference("B000000001")
            .with_role("product.json", "record")
            .with_role("photo-1.jpg", "photo")
            .with_role("photo-2.jpg", "photo")
            .with_role("photo-3.jpg", "photo");

        assert_eq!(delivered, Delivered::Sent(SlotNumber::new(1)));
        assert_eq!(
            photos,
            [
                ("photo-1.jpg", "https://images.example.com/1.jpg".into()),
                ("photo-2.jpg", "https://images.example.com/3.jpg".into()),
                ("photo-3.jpg", "https://images.example.com/4.jpg".into()),
            ]
        );
        assert_eq!(
            record,
            json!({
                "asin": "B000000001",
                "title": "Big white floor lamp",
                "price": { "amount": "149.95", "currency": "AED" },
                "url": "https://www.amazon.ae/dp/B000000001",
                "description": "A lamp that stands on the floor.",
                "details": { "Sold by": "John Doe Lamps" },
                "photos": [
                    "https://images.example.com/1.jpg",
                    "https://images.example.com/gone.jpg",
                    "https://images.example.com/3.jpg",
                    "https://images.example.com/4.jpg",
                    "https://images.example.com/5.jpg"
                ],
            })
        );
        assert_eq!(
            *broker.readies.lock().await,
            [(order_id(1), SlotNumber::new(1), envelope)]
        );
    }

    #[tokio::test]
    async fn the_price_on_the_page_is_the_one_told_and_the_one_that_has_to_be_news() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let mut told = Told::new();
        let lamps = Search::new("floor lamp", None);
        let action = DeliverProduct::new(&broker, &reservations, &site);

        // what the search lists the lamp at, and what its page says then
        for (listed, shown) in [(150, 100), (100, 100), (80, 100), (80, 99), (90, 90)] {
            let lamp = lamp("B000000001", listed);
            site.show(lamp.asin(), FakeSite::plain_page(shown)).await;

            action
                .run(
                    order_id(1),
                    &lamps,
                    &lamp,
                    &mut told,
                    datetime!(2026-12-16 12:00 UTC),
                )
                .await
                .unwrap();
        }

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(titles, ["Big lamp, 100 AED", "Big lamp, 90 AED"]);
    }

    #[tokio::test]
    async fn a_product_sold_out_or_priced_past_the_search_since_is_not_offered() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let mut told = Told::new();
        let lamps = Search::new("floor lamp", Some(Aed::new(200, 0)));
        let now = datetime!(2026-12-16 12:00 UTC);

        let sold_out = lamp("B000000001", 150);
        let raised = lamp("B000000002", 150);
        site.show(raised.asin(), FakeSite::plain_page(250)).await;

        let action = DeliverProduct::new(&broker, &reservations, &site);

        let delivered = [
            action.run(order_id(1), &lamps, &sold_out, &mut told, now).await.unwrap(),
            action.run(order_id(1), &lamps, &raised, &mut told, now).await.unwrap(),
        ];

        assert_eq!(delivered, [Delivered::NotOffered, Delivered::NotOffered]);
        assert!(broker.slots.lock().await.is_empty());
        assert!(told.is_news(&sold_out));
    }

    #[tokio::test]
    async fn a_page_drop_the_search_does_not_show_is_not_seen() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let lamps = Search::new("floor lamp", None);
        let now = datetime!(2026-12-16 12:00 UTC);
        let mut told = Told::new();

        told.tell(&lamp("B000000001", 100));
        site.show(lamp("B000000001", 130).asin(), FakeSite::plain_page(90)).await;

        let delivered = DeliverProduct::new(&broker, &reservations, &site)
            .run(
                order_id(1),
                &lamps,
                &lamp("B000000001", 130),
                &mut told,
                now,
            )
            .await
            .unwrap();

        assert_eq!(delivered, Delivered::Known);
        assert_eq!(*site.opened.lock().await, 0);
        assert!(broker.readies.lock().await.is_empty());
    }

    #[tokio::test]
    async fn after_a_restart_the_broker_says_what_was_told_and_no_page_is_read() {
        let broker = FakeBroker::new();
        let site = FakeSite::new();
        let lamps = Search::new("floor lamp", None);
        let lamp = lamp("B000000001", 150);
        let now = datetime!(2026-12-16 12:00 UTC);
        site.show(lamp.asin(), FakeSite::plain_page(150)).await;

        let mut delivered = Vec::new();

        for _ in 0..2 {
            let reservations = Reservations::new();
            let action = DeliverProduct::new(&broker, &reservations, &site);

            delivered
                .push(action.run(order_id(1), &lamps, &lamp, &mut Told::new(), now).await.unwrap());
        }

        assert_eq!(
            delivered,
            [Delivered::Sent(SlotNumber::new(1)), Delivered::Known]
        );
        assert_eq!(*site.opened.lock().await, 1);
    }
}
