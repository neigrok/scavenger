use counterparty::taking::broker::{BrokerError, Envelope, File, SlotNumber};
use counterparty::taking::courier::{self, Courier, Parcel, Photo};
use futures_util::future::join_all;
use noon_domain::product::Product;
use noon_domain::search::Search;
use noon_domain::told::Told;
use order_content::offer::{OfferPrice, OfferSheet};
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

// the order has been told of a product that was sent or is held, at the price it carries here
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivered {
    Sent(SlotNumber, Product),
    // the order already holds it
    Held(Product),
    // it is no news to the order
    Known,
    // its page doesn't offer it now, or only past the search's price
    NotOffered,
}

// hands an order a product the search says is news, as the product's own answer shows it now: its record, and
// its first photos. The search's price is the cheap signal that decides whether the page is read at all; once
// read, the price its page asks for the offer listed is what the order is told, and what has to be news
pub struct DeliverProduct<'a> {
    site: &'a dyn Site,
}

impl<'a> DeliverProduct<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(
        &self,
        search: &Search,
        listed: &Product,
        told: &Told,
        courier: &Courier<'_>,
        now: OffsetDateTime,
    ) -> Result<Delivered, DeliverProductError> {
        if !told.is_news(listed) {
            return Ok(Delivered::Known);
        }

        // the broker remembers what a counterparty that restarted doesn't, and saves it the page
        if courier.holds(&listed.item()) {
            return Ok(Delivered::Held(listed.clone()));
        }

        let fingerprint = listed.fingerprint();
        if let Some(repeated) = courier.repeat(&listed.item(), &fingerprint, now).await? {
            return Ok(match repeated {
                courier::Delivered::Sent(slot) => Delivered::Sent(slot, listed.clone()),
                courier::Delivered::Held => Delivered::Held(listed.clone()),
            });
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

        if courier.holds(&shown.item()) {
            return Ok(Delivered::Held(shown));
        }

        let url = shown.url();
        let details = page.details(offer);
        let record = json!({
            "sku": shown.sku().as_str(),
            "title": shown.title(),
            "price": { "amount": shown.price().amount(), "currency": "AED" },
            "url": url,
            "description": page.description(),
            "details": details,
            "photos": page.photos(),
        });

        let record = File::new(
            "product.json",
            "application/json",
            record.to_string().into_bytes(),
        );

        let said = |name: &str| details.get(name).map(String::as_str);
        let price = OfferPrice::new(&shown.price().amount(), "AED");
        let sheet = OfferSheet::new(Some(price))
            .with_text("seller_type", Some("shop"))
            .with_text("seller", said("Seller"))
            .with_rating(said("Rating"))
            .with_details(&details);
        let offer = File::new(
            OfferSheet::FILE,
            "application/json",
            sheet.json().into_bytes(),
        );

        let envelope = Envelope::new(now, &shown.headline())
            .with_url(&url)
            .with_reference(shown.sku().as_str());
        let mut parcel =
            Parcel::new(envelope).with_file(record, "record").with_file(offer, OfferSheet::ROLE);

        let urls = page.photos().iter().take(PHOTOS).map(String::as_str).collect::<Vec<_>>();
        let known = courier.known_photos(&urls).await?;
        let photos = join_all(urls.iter().map(async |url| {
            if let Some(photo) = known.photo(url) {
                return Ok(photo);
            }

            let photo = self.site.photo(url).await?;

            Ok::<_, SiteError>(Photo::new(photo.media_type(), photo.bytes().to_vec()).with_url(url))
        }))
        .await;
        let is_whole = photos.iter().all(Result::is_ok);

        for (url, photo) in urls.iter().zip(photos) {
            match photo {
                Ok(photo) => parcel = parcel.with_photo(photo),
                // a product is worth telling without one of its photos
                Err(error) => {
                    warn!(%error, url, "the photo can't be read, so the product goes without it");
                }
            }
        }

        // short of a photo, or priced on its page as the search doesn't show it, it is read again at the next look
        if is_whole && shown.price() == listed.price() {
            parcel = parcel.with_fingerprint(fingerprint);
        }

        Ok(match courier.deliver(&shown.item(), &parcel).await? {
            courier::Delivered::Sent(slot) => Delivered::Sent(slot, shown),
            courier::Delivered::Held => Delivered::Held(shown),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use counterparty::taking::testing::FakeBroker;
    use counterparty_domain::fingerprint::Fingerprint;
    use noon_domain::price::Aed;
    use noon_domain::product::{Offer, OfferCode, ProductPage};
    use serde_json::Value;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, chair, order_id};

    #[tokio::test]
    async fn a_product_goes_at_the_offer_listed_with_its_first_four_photos_that_read() {
        let broker = FakeBroker::new();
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

        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let delivered = DeliverProduct::new(&site)
            .run(&chairs, &listed, &Told::new(), &courier, now)
            .await
            .unwrap();

        let uploads = broker.uploads.lock().await;
        let photos = uploads[2..]
            .iter()
            .map(|(_, _, file)| (file.name(), String::from_utf8_lossy(file.bytes())))
            .collect::<Vec<_>>();
        let record: Value = serde_json::from_slice(uploads[0].2.bytes()).unwrap();
        let offer: Value = serde_json::from_slice(uploads[1].2.bytes()).unwrap();
        let envelope = Envelope::new(now, "Big white office chair, 149.95 AED")
            .with_url(&listed.url())
            .with_reference("Z34A2D5A0CF36C8702691Z")
            .with_role("product.json", "record")
            .with_role("offer.json", "offer")
            .with_role("photo-1.jpg", "photo")
            .with_role("photo-2.jpg", "photo")
            .with_role("photo-3.jpg", "photo")
            .with_file_fingerprint(
                "photo-1.jpg",
                Fingerprint::photo("https://f.nooncdn.com/p/pzsku/1.jpg"),
            )
            .with_file_fingerprint(
                "photo-2.jpg",
                Fingerprint::photo("https://f.nooncdn.com/p/pzsku/3.jpg"),
            )
            .with_file_fingerprint(
                "photo-3.jpg",
                Fingerprint::photo("https://f.nooncdn.com/p/pzsku/4.jpg"),
            );

        let shown = Product::new(
            listed.sku().clone(),
            listed.offer().clone(),
            "office-chair-fits",
            "Big white office chair",
            Aed::new(149, 95),
        );

        assert_eq!(delivered, Delivered::Sent(SlotNumber::new(1), shown));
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
            offer,
            json!({
                "price": { "amount": "149.95", "currency": "AED" },
                "attributes": { "seller_type": "shop",
                    "seller": "John Doe Chairs",
                    "colour": "White",
                    "variant": "Large",
                    "variants_to_buy": "Large for 149.95 AED; Small for 250 AED" }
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
        let site = FakeSite::new();
        let mut told = Told::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let chairs = Search::new("office chair", None);
        let action = DeliverProduct::new(&site);

        // what the search lists the chair at, and what its page says then
        for (listed, shown) in [(150, 100), (100, 100), (80, 100), (80, 99), (90, 90)] {
            let chair = chair("Z34A2D5A0CF36C8702691Z", listed);
            site.show(chair.sku(), FakeSite::plain_page(shown)).await;

            let delivered = action
                .run(
                    &chairs,
                    &chair,
                    &told,
                    &courier,
                    datetime!(2026-12-16 12:00 UTC),
                )
                .await
                .unwrap();

            if let Delivered::Sent(_, shown) | Delivered::Held(shown) = delivered {
                told.tell(&shown);
            }
        }

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(titles, ["Big chair, 100 AED", "Big chair, 90 AED"]);
    }

    #[tokio::test]
    async fn a_product_sold_out_or_priced_past_the_search_since_is_not_offered() {
        let broker = FakeBroker::new();
        let site = FakeSite::new();
        let told = Told::new();
        let chairs = Search::new("office chair", Some(Aed::new(200, 0)));
        let now = datetime!(2026-12-16 12:00 UTC);

        let sold_out = chair("Z34A2D5A0CF36C8702691Z", 150);
        let raised = chair("Z3F3AF7371FDEB78AA650Z", 150);
        site.show(raised.sku(), FakeSite::plain_page(250)).await;

        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let action = DeliverProduct::new(&site);

        let delivered = [
            action.run(&chairs, &sold_out, &told, &courier, now).await.unwrap(),
            action.run(&chairs, &raised, &told, &courier, now).await.unwrap(),
        ];

        assert_eq!(delivered, [Delivered::NotOffered, Delivered::NotOffered]);
        assert!(broker.slots.lock().await.is_empty());
        assert!(told.is_news(&sold_out));
    }

    #[tokio::test]
    async fn a_page_drop_the_search_does_not_show_is_not_seen() {
        let broker = FakeBroker::new();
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

        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let delivered = DeliverProduct::new(&site)
            .run(
                &chairs,
                &chair("Z34A2D5A0CF36C8702691Z", 130),
                &told,
                &courier,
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
            let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
            let action = DeliverProduct::new(&site);

            delivered.push(action.run(&chairs, &chair, &Told::new(), &courier, now).await.unwrap());
        }

        assert_eq!(
            delivered,
            [
                Delivered::Sent(SlotNumber::new(1), chair.clone()),
                Delivered::Held(chair)
            ]
        );
        assert_eq!(*site.opened.lock().await, 1);
    }
}
