use finder::broker::{Broker, BrokerError, Envelope, File, OrderId, ReservationId, SlotNumber};
use finder::reservations::Reservations;
use noon_domain::product::Product;
use noon_domain::search::Search;
use noon_domain::told::Told;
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

// hands an order a product the search says is news, as the product's own answer shows it now: its record, and
// its first photos. The search's price is the cheap signal that decides whether the page is read at all; once
// read, the price its page asks for the offer listed is what the order is told, and what has to be news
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

        let Some(page) = self.site.product(listed.sku()).await? else {
            return Ok(Delivered::NotOffered);
        };

        let Some(offer) = page.offer(listed) else {
            return Ok(Delivered::NotOffered);
        };

        let shown = page.product(listed, offer);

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

        let url = shown.url();
        let record = json!({
            "sku": shown.sku().as_str(),
            "title": shown.title(),
            "price": { "amount": shown.price().amount(), "currency": "AED" },
            "url": url,
            "description": page.description(),
            "details": page.details(offer),
            "photos": page.photos(),
        });

        let mut files = vec![File::new(
            "product.json",
            "application/json",
            record.to_string().into_bytes(),
        )];
        let mut envelope = Envelope::new(now, &shown.headline())
            .with_url(&url)
            .with_reference(shown.sku().as_str())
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
                "image/avif" => "avif",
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

    use finder::testing::FakeBroker;
    use noon_domain::price::Aed;
    use noon_domain::product::{Offer, OfferCode, ProductPage};
    use serde_json::Value;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, chair, order_id};

    #[tokio::test]
    async fn a_product_goes_at_the_offer_listed_with_its_first_four_photos_that_read() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let chairs = Search::new("office chair", Some(Aed::new(200, 0)));
        let listed = chair("Z34A2D5A0CF36C8702691Z", 150);
        let now = datetime!(2026-12-16 12:00 UTC);

        // its page shows another size first, which costs more than the search's most
        let small = Offer::new(
            OfferCode::new("offer-2"),
            "Small",
            Aed::new(250, 0),
            BTreeMap::from([("Seller".to_owned(), "Another seller".to_owned())]),
        );
        let large = Offer::new(
            listed.offer().clone(),
            "Large",
            Aed::new(149, 95),
            BTreeMap::from([("Seller".to_owned(), "John Doe Chairs".to_owned())]),
        );
        let page = ProductPage::new(
            "Big white office chair",
            "A chair that turns.",
            BTreeMap::from([("Colour".to_owned(), "White".to_owned())]),
            ["1.jpg", "gone.avif", "3.jpg", "4.jpg", "5.jpg"]
                .map(|photo| format!("https://f.nooncdn.com/p/pzsku/{photo}"))
                .to_vec(),
            vec![small, large],
        );
        site.show(listed.sku(), page).await;

        let delivered = DeliverProduct::new(&broker, &reservations, &site)
            .run(order_id(1), &chairs, &listed, &mut Told::new(), now)
            .await
            .unwrap();

        let uploads = broker.uploads.lock().await;
        let photos = uploads[1..]
            .iter()
            .map(|(_, _, file)| (file.name(), String::from_utf8_lossy(file.bytes())))
            .collect::<Vec<_>>();
        let record: Value = serde_json::from_slice(uploads[0].2.bytes()).unwrap();
        let envelope = Envelope::new(now, "Big white office chair, 149.95 AED")
            .with_url(&listed.url())
            .with_reference("Z34A2D5A0CF36C8702691Z")
            .with_role("product.json", "record")
            .with_role("photo-1.jpg", "photo")
            .with_role("photo-2.jpg", "photo")
            .with_role("photo-3.jpg", "photo");

        assert_eq!(delivered, Delivered::Sent(SlotNumber::new(1)));
        assert_eq!(
            photos,
            [
                ("photo-1.jpg", "https://f.nooncdn.com/p/pzsku/1.jpg".into()),
                ("photo-2.jpg", "https://f.nooncdn.com/p/pzsku/3.jpg".into()),
                ("photo-3.jpg", "https://f.nooncdn.com/p/pzsku/4.jpg".into()),
            ]
        );
        assert_eq!(
            record,
            json!({
                "sku": "Z34A2D5A0CF36C8702691Z",
                "title": "Big white office chair",
                "price": { "amount": "149.95", "currency": "AED" },
                "url": "https://www.noon.com/uae-en/office-chair-fits/Z34A2D5A0CF36C8702691Z/p/",
                "description": "A chair that turns.",
                "details": {
                    "Colour": "White",
                    "Seller": "John Doe Chairs",
                    "Variant": "Large",
                    "Variants to buy": "Large for 149.95 AED; Small for 250 AED"
                },
                "photos": [
                    "https://f.nooncdn.com/p/pzsku/1.jpg",
                    "https://f.nooncdn.com/p/pzsku/gone.avif",
                    "https://f.nooncdn.com/p/pzsku/3.jpg",
                    "https://f.nooncdn.com/p/pzsku/4.jpg",
                    "https://f.nooncdn.com/p/pzsku/5.jpg"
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
        let chairs = Search::new("office chair", None);
        let action = DeliverProduct::new(&broker, &reservations, &site);

        // what the search lists the chair at, and what its page says then
        for (listed, shown) in [(150, 100), (100, 100), (80, 100), (80, 99), (90, 90)] {
            let chair = chair("Z34A2D5A0CF36C8702691Z", listed);
            site.show(chair.sku(), FakeSite::plain_page(shown)).await;

            action
                .run(
                    order_id(1),
                    &chairs,
                    &chair,
                    &mut told,
                    datetime!(2026-12-16 12:00 UTC),
                )
                .await
                .unwrap();
        }

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(titles, ["Big chair, 100 AED", "Big chair, 90 AED"]);
    }

    #[tokio::test]
    async fn a_product_sold_out_or_priced_past_the_search_since_is_not_offered() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let mut told = Told::new();
        let chairs = Search::new("office chair", Some(Aed::new(200, 0)));
        let now = datetime!(2026-12-16 12:00 UTC);

        let sold_out = chair("Z34A2D5A0CF36C8702691Z", 150);
        let raised = chair("Z3F3AF7371FDEB78AA650Z", 150);
        site.show(raised.sku(), FakeSite::plain_page(250)).await;

        let action = DeliverProduct::new(&broker, &reservations, &site);

        let delivered = [
            action.run(order_id(1), &chairs, &sold_out, &mut told, now).await.unwrap(),
            action.run(order_id(1), &chairs, &raised, &mut told, now).await.unwrap(),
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
        let chairs = Search::new("office chair", None);
        let now = datetime!(2026-12-16 12:00 UTC);
        let mut told = Told::new();

        told.tell(&chair("Z34A2D5A0CF36C8702691Z", 100));
        site.show(
            chair("Z34A2D5A0CF36C8702691Z", 130).sku(),
            FakeSite::plain_page(90),
        )
        .await;

        let delivered = DeliverProduct::new(&broker, &reservations, &site)
            .run(
                order_id(1),
                &chairs,
                &chair("Z34A2D5A0CF36C8702691Z", 130),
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
        let chairs = Search::new("office chair", None);
        let chair = chair("Z34A2D5A0CF36C8702691Z", 150);
        let now = datetime!(2026-12-16 12:00 UTC);
        site.show(chair.sku(), FakeSite::plain_page(150)).await;

        let mut delivered = Vec::new();

        for _ in 0..2 {
            let reservations = Reservations::new();
            let action = DeliverProduct::new(&broker, &reservations, &site);

            delivered.push(
                action.run(order_id(1), &chairs, &chair, &mut Told::new(), now).await.unwrap(),
            );
        }

        assert_eq!(
            delivered,
            [Delivered::Sent(SlotNumber::new(1)), Delivered::Known]
        );
        assert_eq!(*site.opened.lock().await, 1);
    }
}
