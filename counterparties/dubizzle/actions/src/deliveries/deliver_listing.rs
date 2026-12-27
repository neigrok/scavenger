use counterparty::taking::broker::{BrokerError, Envelope, File, SlotNumber};
use counterparty::taking::courier::{self, Courier, Parcel, Photo};
use dubizzle_domain::listing::{Aed, Listing};
use dubizzle_domain::search::Search;
use futures_util::future::join_all;
use order_content::offer::OfferSheet;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tracing::warn;

use crate::deliveries::offer_sheet::offer_sheet;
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
    // the listing is gone, or priced past the search since
    Moot,
}

impl From<courier::Delivered> for Delivered {
    fn from(delivered: courier::Delivered) -> Self {
        match delivered {
            courier::Delivered::Sent(slot) => Delivered::Sent(slot),
            courier::Delivered::Held => Delivered::Held,
        }
    }
}

// hands a listing to an order as its page shows it now: its record, the offer it makes, and its first photos. One that
// a search shows as it did before is handed over as it was, its page unopened
pub struct DeliverListing<'a> {
    site: &'a dyn Site,
}

impl<'a> DeliverListing<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(
        &self,
        search: &Search,
        listing: &Listing,
        courier: &Courier<'_>,
        now: OffsetDateTime,
    ) -> Result<Delivered, DeliverListingError> {
        if courier.holds(&listing.item()) {
            return Ok(Delivered::Held);
        }

        let fingerprint = listing.fingerprint(search.section());
        if let Some(repeated) = courier.repeat(&listing.item(), &fingerprint, now).await? {
            return Ok(Delivered::from(repeated));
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

        let record = File::new(
            "listing.json",
            "application/json",
            record.to_string().into_bytes(),
        );
        let sheet = offer_sheet(search.section(), &page, now);
        let offer = File::new(
            OfferSheet::FILE,
            "application/json",
            sheet.json().into_bytes(),
        );
        let envelope =
            Envelope::new(now, &title).with_url(shown.url()).with_reference(shown.id().as_str());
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
                // a listing is worth telling without one of its photos
                Err(error) => {
                    warn!(%error, url, "the photo can't be read, so the listing goes without it");
                }
            }
        }

        // short of a photo, or priced on its page as the search doesn't show it, it is read again at the next look
        if is_whole && shown.price() == listing.price() {
            parcel = parcel.with_fingerprint(fingerprint);
        }

        Ok(Delivered::from(
            courier.deliver(&listing.item(), &parcel).await?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use counterparty::taking::testing::FakeBroker;
    use counterparty_domain::fingerprint::Fingerprint;
    use dubizzle_domain::listing::{Listing, ListingId, ListingPage};
    use dubizzle_domain::search::Section;
    use serde_json::Value;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeSite, listing, order_id};

    #[tokio::test]
    async fn a_listing_goes_once_with_its_record_and_those_of_its_first_four_photos_that_read() {
        let broker = FakeBroker::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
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

        let action = DeliverListing::new(&site);

        let first = action.run(&sofas, &sofa, &courier, now).await.unwrap();
        let second = action.run(&sofas, &sofa, &courier, now).await.unwrap();

        let uploaded = broker
            .uploads
            .lock()
            .await
            .iter()
            .skip(2)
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
            .with_role("offer.json", "offer")
            .with_role("photo-1.jpg", "photo")
            .with_role("photo-2.jpg", "photo")
            .with_role("photo-3.jpg", "photo")
            .with_file_fingerprint(
                "photo-1.jpg",
                Fingerprint::photo("https://images.example.com/1.jpg"),
            )
            .with_file_fingerprint(
                "photo-2.jpg",
                Fingerprint::photo("https://images.example.com/3.jpg"),
            )
            .with_file_fingerprint(
                "photo-3.jpg",
                Fingerprint::photo("https://images.example.com/4.jpg"),
            );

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
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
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

        DeliverListing::new(&site).run(&rentals, &rental, &courier, now).await.unwrap();

        let uploads = broker.uploads.lock().await;
        let record: Value = serde_json::from_slice(uploads[0].2.bytes()).unwrap();
        let envelope = Envelope::new(now, "Toyota Corolla 2025 for rent, 2,000 AED a month")
            .with_url("https://uae.dubizzle.com/motors/rental-cars/303")
            .with_reference("303")
            .with_role("listing.json", "record")
            .with_role("offer.json", "offer")
            .with_fingerprint(rental.fingerprint(Section::RentalCars));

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
    async fn a_listing_listed_as_before_goes_again_unopened_and_a_cheaper_one_brings_only_new_photos()
     {
        let broker = FakeBroker::new();
        let site = FakeSite::new();
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let sofa = listing("101", 900);
        let cheaper_sofa = listing("101", 800);
        let now = datetime!(2026-12-13 12:00 UTC);
        let show = async |listing: &Listing, photos: &[&str]| {
            let photos = photos.iter().map(|&photo| photo.to_owned()).collect();
            let page = ListingPage::new(listing.clone(), "Barely used.", BTreeMap::new(), photos);

            site.pages_of_listings.lock().await.insert(listing.id().clone(), page);
        };
        let deliver = async |order: u128, listing: &Listing| {
            let courier = Courier::assigned(&broker, order_id(order)).await.unwrap();

            DeliverListing::new(&site).run(&sofas, listing, &courier, now).await.unwrap()
        };

        show(&sofa, &["front.jpg"]).await;
        let found = deliver(1, &sofa).await;
        let found_the_same = deliver(2, &sofa).await;
        let opened_by_then = *site.opened.lock().await;

        show(&cheaper_sofa, &["front.jpg", "back.jpg"]).await;
        let found_cheaper = deliver(3, &cheaper_sofa).await;

        let readies = broker.readies.lock().await;
        let told = readies
            .iter()
            .map(|(_, _, envelope)| (envelope.title(), envelope.roles().len()))
            .collect::<Vec<_>>();
        assert_eq!(
            [found, found_the_same, found_cheaper],
            [Delivered::Sent(SlotNumber::new(1)); 3]
        );
        assert_eq!((opened_by_then, *site.opened.lock().await), (1, 2));
        assert_eq!(*site.fetched.lock().await, ["front.jpg", "back.jpg"]);
        assert_eq!(
            told,
            [
                ("Grey corner sofa, 900 AED", 3),
                ("Grey corner sofa, 900 AED", 3),
                ("Grey corner sofa, 800 AED", 4),
            ]
        );
    }

    #[tokio::test]
    async fn a_listing_priced_past_the_search_since_is_not_delivered() {
        let broker = FakeBroker::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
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

        let delivered = DeliverListing::new(&site)
            .run(&sofas, &found, &courier, datetime!(2026-12-13 12:00 UTC))
            .await
            .unwrap();

        assert_eq!(delivered, Delivered::Moot);
        assert!(broker.slots.lock().await.is_empty());
    }
}
