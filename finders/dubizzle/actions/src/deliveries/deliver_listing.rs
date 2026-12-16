use dubizzle_domain::listing::{Aed, Listing};
use dubizzle_domain::search::Search;
use finder::broker::{Broker, BrokerError, Envelope, File, OrderId, ReservationId, SlotNumber};
use finder::reservations::Reservations;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tracing::warn;

use crate::site::{Site, SiteError};

// a delivery carries this many photos at most: the listing's page holds the rest
const PHOTOS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum DeliverListingError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Site(#[from] SiteError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivered {
    Sent(SlotNumber),
    // the order already holds it
    Held,
    // the listing is gone, priced past the search since, or the order ended
    Moot,
}

// hands a listing to an order as its page shows it now: its record, and its first photos
pub struct DeliverListing<'a> {
    broker: &'a dyn Broker,
    reservations: &'a Reservations,
    site: &'a dyn Site,
}

impl<'a> DeliverListing<'a> {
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
        listing: &Listing,
        now: OffsetDateTime,
    ) -> Result<Delivered, DeliverListingError> {
        let reservation = ReservationId::new(order, &listing.item());

        if self.reservations.holds(self.broker, order, reservation).await? {
            return Ok(Delivered::Held);
        }

        let Some(page) = self.site.listing(search.section(), listing).await? else {
            return Ok(Delivered::Moot);
        };

        let shown = page.listing();

        // the page is the listing as it stands: one priced past the search since is no longer the order's
        if !search.admits(shown) {
            return Ok(Delivered::Moot);
        }

        let record = json!({
            "id": shown.id().as_str(),
            "title": shown.title(),
            "price_aed": shown.price().map(Aed::value),
            "rent_period": search.section().rent_period(),
            "url": shown.url(),
            "location": shown.location(),
            "posted_at": shown.posted_at().and_then(|posted_at| posted_at.format(&Rfc3339).ok()),
            "description": page.description(),
            "details": page.details(),
            "photos": page.photos(),
        });
        let title = match shown.price() {
            Some(price) => format!(
                "{}, {}",
                shown.title(),
                search.section().written_price(price)
            ),
            None => shown.title().to_owned(),
        };

        let mut files = vec![File::new(
            "listing.json",
            "application/json",
            record.to_string().into_bytes(),
        )];
        let mut envelope = Envelope::new(now, &title)
            .with_url(shown.url())
            .with_reference(shown.id().as_str())
            .with_role("listing.json", "record");

        for url in page.photos().iter().take(PHOTOS) {
            let photo = match self.site.photo(url).await {
                Ok(photo) => photo,
                // a listing is worth telling without one of its photos
                Err(error) => {
                    warn!(%error, url, "the photo can't be read, so the listing goes without it");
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

        let slot = match self.broker.reserve(order, reservation).await {
            Ok(slot) => slot,
            Err(error) if error.closed_order() => return Ok(Delivered::Moot),
            Err(error) => return Err(error.into()),
        };

        for file in &files {
            match self.broker.upload(order, slot, file).await {
                Ok(()) => {}
                Err(error) if error.closed_order() => return Ok(Delivered::Moot),
                Err(error) => return Err(error.into()),
            }
        }

        match self.broker.ready(order, slot, &envelope).await {
            Ok(()) => {}
            Err(error) if error.closed_order() => return Ok(Delivered::Moot),
            Err(error) => return Err(error.into()),
        }

        self.reservations.take(order, reservation).await;

        Ok(Delivered::Sent(slot))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use dubizzle_domain::listing::{Listing, ListingId, ListingPage};
    use dubizzle_domain::search::Section;
    use finder::testing::FakeBroker;
    use serde_json::Value;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, listing, order_id};

    #[tokio::test]
    async fn a_listing_goes_once_with_its_record_and_those_of_its_first_four_photos_that_read() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let sofas = Search::new(
            Section::Classifieds,
            "corner sofa",
            Some(Aed::new(1000)),
            None,
        );
        let sofa = listing("101", 900);
        let now = datetime!(2026-12-13 12:00 UTC);

        let photos = ["1.jpg", "gone.jpg", "3.jpg", "4.jpg", "5.jpg"]
            .map(|photo| format!("https://images.example.com/{photo}"))
            .to_vec();
        let details = BTreeMap::from([("Condition".to_owned(), "Used".to_owned())]);
        site.pages_of_listings.lock().await.insert(
            sofa.id().clone(),
            ListingPage::new(
                sofa.clone(),
                "A grey corner sofa, barely used.",
                details,
                photos,
            ),
        );

        let action = DeliverListing::new(&broker, &reservations, &site);

        let first = action.run(order_id(1), &sofas, &sofa, now).await.unwrap();
        let second = action.run(order_id(1), &sofas, &sofa, now).await.unwrap();

        let uploaded = broker
            .uploads
            .lock()
            .await
            .iter()
            .skip(1)
            .map(|(_, _, file)| {
                (
                    file.name().to_owned(),
                    String::from_utf8_lossy(file.bytes()).into_owned(),
                )
            })
            .collect::<Vec<_>>();
        let envelope = Envelope::new(now, "Grey corner sofa, 900 AED")
            .with_url("https://uae.dubizzle.com/classified/101")
            .with_reference("101")
            .with_role("listing.json", "record")
            .with_role("photo-1.jpg", "photo")
            .with_role("photo-2.jpg", "photo")
            .with_role("photo-3.jpg", "photo");

        assert_eq!(first, Delivered::Sent(SlotNumber::new(1)));
        assert_eq!(second, Delivered::Held);
        assert_eq!(
            uploaded,
            [
                ("photo-1.jpg", "https://images.example.com/1.jpg"),
                ("photo-2.jpg", "https://images.example.com/3.jpg"),
                ("photo-3.jpg", "https://images.example.com/4.jpg"),
            ]
            .map(|(name, bytes)| (name.to_owned(), bytes.to_owned()))
        );
        assert_eq!(
            *broker.readies.lock().await,
            [(order_id(1), SlotNumber::new(1), envelope)]
        );
    }

    #[tokio::test]
    async fn a_rent_is_delivered_with_the_time_its_price_is_for() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let rentals = Search::new(
            Section::RentalCars,
            "toyota corolla",
            Some(Aed::new(3000)),
            None,
        );
        let rental = Listing::new(
            ListingId::new("303"),
            "Toyota Corolla 2025 for rent",
            Some(Aed::new(2000)),
            "https://uae.dubizzle.com/motors/rental-cars/303",
        );
        let now = datetime!(2026-12-13 12:00 UTC);

        site.pages_of_listings.lock().await.insert(
            rental.id().clone(),
            ListingPage::new(
                rental.clone(),
                "Monthly rent, insurance included.",
                BTreeMap::new(),
                Vec::new(),
            ),
        );

        DeliverListing::new(&broker, &reservations, &site)
            .run(order_id(1), &rentals, &rental, now)
            .await
            .unwrap();

        let uploads = broker.uploads.lock().await;
        let record: Value = serde_json::from_slice(uploads[0].2.bytes()).unwrap();
        let envelope = Envelope::new(now, "Toyota Corolla 2025 for rent, 2,000 AED a month")
            .with_url("https://uae.dubizzle.com/motors/rental-cars/303")
            .with_reference("303")
            .with_role("listing.json", "record");

        assert_eq!(
            record,
            json!({
                "id": "303",
                "title": "Toyota Corolla 2025 for rent",
                "price_aed": 2000,
                "rent_period": "a month",
                "url": "https://uae.dubizzle.com/motors/rental-cars/303",
                "location": null,
                "posted_at": null,
                "description": "Monthly rent, insurance included.",
                "details": {},
                "photos": [],
            })
        );
        assert_eq!(
            *broker.readies.lock().await,
            [(order_id(1), SlotNumber::new(1), envelope)]
        );
    }

    #[tokio::test]
    async fn a_listing_priced_past_the_search_since_is_not_delivered() {
        let broker = FakeBroker::new();
        let reservations = Reservations::new();
        let site = FakeSite::new();
        let sofas = Search::new(
            Section::Classifieds,
            "corner sofa",
            Some(Aed::new(1000)),
            None,
        );
        let found = listing("101", 900);
        let raised = listing("101", 1200);

        site.pages_of_listings.lock().await.insert(
            found.id().clone(),
            ListingPage::new(raised, "", BTreeMap::new(), Vec::new()),
        );

        let delivered = DeliverListing::new(&broker, &reservations, &site)
            .run(order_id(1), &sofas, &found, datetime!(2026-12-13 12:00 UTC))
            .await
            .unwrap();

        assert_eq!(delivered, Delivered::Moot);
        assert!(broker.slots.lock().await.is_empty());
    }
}
