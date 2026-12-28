use order_content::offer::{OfferPrice, OfferSheet};
use time::OffsetDateTime;
use used_cars_domain::ad::Ad;

// a car's own page as it reads now: the ad, the site's record of it as found, and what that says in typed values
#[derive(Clone, Debug, PartialEq)]
pub struct AdPage {
    ad: Ad,
    name: String,
    record: String,
    offer: OfferSheet,
    schema: Option<String>,
    photos: Vec<String>,
}

impl AdPage {
    pub fn new(ad: Ad, name: &str, record: String, offer: OfferSheet) -> Self {
        Self {
            ad,
            name: name.to_owned(),
            record,
            offer,
            schema: None,
            photos: Vec::new(),
        }
    }

    // the page's schema.org `Car`, where it embeds one
    pub fn with_schema(self, schema: String) -> Self {
        Self {
            schema: Some(schema),
            ..self
        }
    }

    // the addresses of all its photos, where the page tells them
    pub fn with_photos(self, photos: Vec<String>) -> Self {
        Self { photos, ..self }
    }

    pub fn ad(&self) -> &Ad {
        &self.ad
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn record(&self) -> &str {
        &self.record
    }

    pub fn offer(&self) -> &OfferSheet {
        &self.offer
    }

    pub fn schema(&self) -> Option<&str> {
        self.schema.as_deref()
    }

    pub fn photos(&self) -> &[String] {
        &self.photos
    }
}

// what every ad says of its car, by the names of docs/offers.md; a site adds what else its record tells
pub fn offer_sheet(ad: &Ad, now: OffsetDateTime) -> OfferSheet {
    let kind = format!("{} {}", ad.make().title(), ad.model().title());
    let price = OfferPrice::new(&ad.price().amount().to_string(), "AED");

    let age = (now.year() - i32::from(ad.year().value())).max(1);
    let km = f64::from(ad.km().value());

    OfferSheet::new(Some(price))
        .with_text("kind", Some(&kind))
        .with_number("year", Some(f64::from(ad.year().value())))
        .with_number("km", Some(km))
        .with_number("km_a_year", Some((km / f64::from(age)).round()))
}
