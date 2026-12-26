use carswitch_domain::listing::Listing;
use scraper::Html;
use serde::Deserialize;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, Transmission};
use used_cars_domain::catalogue::BodySlug;

use crate::names::Names;
use crate::pages::document::{schema, selector};
use crate::pages::venue::Venue;
use web::Mismatch;

pub fn read(
    html: &str,
    url: &str,
    body: Option<&BodySlug>,
    names: &Names,
) -> Result<Listing, Mismatch> {
    let page = Html::parse_document(html);
    let listed = schema(&page, "id-item-list-schema", "a list of ads", url)?;

    let list: ItemList = serde_json::from_str(&listed)
        .map_err(|error| Mismatch::new(url, format!("its list of ads: {error}")))?;

    let ads = list
        .elements
        .iter()
        .map(|element| element.ad(url, body, names))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Listing::new(
        ads,
        last_page(&page, url)?,
        total(&page, url)?,
    ))
}

// a search no car matches says so in a heading, and leaves its list of ads out. The same words are in a script of
// every page, so only the heading counts
pub fn matches_nothing(html: &str, url: &str) -> Result<bool, Mismatch> {
    let page = Html::parse_document(html);
    let headings = selector("h2", url)?;

    Ok(page
        .select(&headings)
        .any(|heading| heading.text().collect::<String>().trim() == "No cars match your search"))
}

fn last_page(page: &Html, url: &str) -> Result<Option<u16>, Mismatch> {
    let selector = selector("a[href]", url)?;

    let last = page
        .select(&selector)
        .filter_map(|anchor| anchor.value().attr("href"))
        .filter_map(|href| href.split("page=").nth(1))
        .filter_map(|page| page.split('&').next())
        .filter_map(|page| page.parse::<u16>().ok())
        .max();

    Ok(last)
}

fn total(page: &Html, url: &str) -> Result<Option<u32>, Mismatch> {
    let selector = selector("h1", url)?;

    let heading: String = match page.select(&selector).next() {
        Some(heading) => heading.text().collect(),
        None => return Ok(None),
    };

    let digits = heading
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(|c| c.is_ascii_digit())
        .collect::<String>();

    Ok(digits.parse::<u32>().ok())
}

#[derive(Deserialize)]
struct ItemList {
    #[serde(rename = "itemListElement", default)]
    elements: Vec<Element>,
}

#[derive(Deserialize)]
struct Element {
    url: String,
    #[serde(rename = "mainEntity")]
    entity: Entity,
}

impl Element {
    fn ad(&self, url: &str, body: Option<&BodySlug>, names: &Names) -> Result<Ad, Mismatch> {
        let venue = Venue::of(&self.url)?;

        let price = self
            .entity
            .price()
            .ok_or_else(|| Mismatch::new(url, format!("a price for the ad in {}", self.url)))?;

        let km = self
            .entity
            .km()
            .ok_or_else(|| Mismatch::new(url, format!("a mileage for the ad in {}", self.url)))?;

        if let Some(name) = self.entity.brand() {
            names.learn_make(&venue.make, name);
        }

        if let Some(name) = &self.entity.model {
            names.learn_model(&venue.make, &venue.model, name);
        }

        let address = venue.url();
        let car = Car::new(
            venue.make,
            venue.model,
            venue.year,
            self.entity.transmission(),
            body.cloned(),
        );

        Ok(Ad::new(
            venue.listing,
            &address,
            Some(venue.city),
            car,
            Kilometres::new(km),
            Aed::new(price),
        ))
    }
}

#[derive(Deserialize)]
struct Entity {
    #[serde(default)]
    brand: Option<Brands>,
    #[serde(default)]
    model: Option<String>,
    #[serde(rename = "mileageFromOdometer", default)]
    mileage: Option<Mileage>,
    #[serde(default)]
    offers: Option<Offers>,
    #[serde(rename = "vehicleTransmission", default)]
    transmission: Option<String>,
}

impl Entity {
    fn brand(&self) -> Option<&str> {
        match &self.brand {
            Some(Brands::One(brand)) => Some(&brand.name),
            Some(Brands::Many(brands)) => brands.first().map(|brand| brand.name.as_str()),
            None => None,
        }
    }

    fn price(&self) -> Option<i64> {
        let offer = match &self.offers {
            Some(Offers::One(offer)) => offer,
            Some(Offers::Many(offers)) => offers.first()?,
            None => return None,
        };

        offer.price.number()
    }

    fn km(&self) -> Option<u32> {
        self.mileage
            .as_ref()
            .and_then(|mileage| mileage.value.number())
            .and_then(|km| u32::try_from(km).ok())
    }

    fn transmission(&self) -> Option<Transmission> {
        match self.transmission.as_deref()? {
            "Automatic" => Some(Transmission::Automatic),
            "Manual" => Some(Transmission::Manual),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Brands {
    One(Brand),
    Many(Vec<Brand>),
}

#[derive(Deserialize)]
struct Brand {
    name: String,
}

#[derive(Deserialize)]
struct Mileage {
    value: Number,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Offers {
    One(Offer),
    Many(Vec<Offer>),
}

#[derive(Deserialize)]
struct Offer {
    price: Number,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Digits(u64),
    Text(String),
}

impl Number {
    fn number(&self) -> Option<i64> {
        match self {
            Number::Digits(digits) => i64::try_from(*digits).ok(),
            Number::Text(text) => {
                text.replace(',', "").parse::<f64>().map(|value| value as i64).ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use used_cars_domain::catalogue::CitySlug;

    use super::*;

    fn page(listed: serde_json::Value) -> String {
        let list = json!({
            "@context": "https://schema.org",
            "@type": "ItemList",
            "url": "https://carswitch.com/uae/used-cars/search",
            "itemListElement": listed,
        });

        format!(
            r#"<html><body>
            <h1>2,593 Used cars for sale in UAE</h1>
            <a href="/uae/used-cars/search?page=109">109</a>
            <script type="application/ld+json" id="id-item-list-schema">{list}</script>
            </body></html>"#
        )
    }

    fn camry(
        brand: serde_json::Value,
        mileage: serde_json::Value,
        offers: serde_json::Value,
    ) -> serde_json::Value {
        json!({
            "@type": "ItemPage",
            "url": "https://carswitch.com/dubai/used-car/toyota/camry/2020/912717",
            "mainEntity": {
                "@type": ["Product", "Car"],
                "name": "2020 Toyota Camry",
                "brand": brand,
                "model": "Camry",
                "vehicleModelDate": "2020",
                "mileageFromOdometer": mileage,
                "vehicleTransmission": "Automatic",
                "offers": offers,
            },
        })
    }

    #[test]
    fn a_listing_page_gives_whole_ads_and_where_it_ends() {
        let html = page(json!([camry(
            json!({ "@type": "Brand", "name": "Toyota" }),
            json!({ "@type": "QuantitativeValue", "value": 84000, "unitCode": "KMT" }),
            json!({ "@type": "Offer", "price": "55000", "priceCurrency": "AED" }),
        )]));

        let listing = read(
            &html,
            "listing",
            Some(&BodySlug::new("sedan").unwrap()),
            &Names::default(),
        )
        .unwrap();
        let ad = &listing.ads()[0];

        assert_eq!(listing.ads().len(), 1);
        assert_eq!(listing.total(), Some(2593));
        assert_eq!(listing.last_page(), Some(109));
        assert_eq!(ad.listing().as_str(), "912717");
        assert_eq!(ad.city(), Some(&CitySlug::new("dubai").unwrap()));
        assert_eq!(ad.price().amount(), 55000);
        assert_eq!(ad.km().value(), 84000);
        assert_eq!(ad.body(), Some(&BodySlug::new("sedan").unwrap()));
        assert_eq!(ad.transmission(), Some(Transmission::Automatic));
    }

    #[test]
    fn carswitchs_other_shapes_of_the_same_ad_read_the_same() {
        let html = page(json!([camry(
            json!([{ "@type": "Brand", "name": "Toyota" }]),
            json!({ "@type": "QuantitativeValue", "value": "84000", "unitCode": "KMT" }),
            json!([{ "@type": "Offer", "price": "55000", "priceCurrency": "AED" }]),
        )]));

        let listing = read(&html, "listing", None, &Names::default()).unwrap();
        let ad = &listing.ads()[0];

        assert_eq!(ad.price().amount(), 55000);
        assert_eq!(ad.km().value(), 84000);
        assert_eq!(ad.body(), None);
    }

    #[test]
    fn a_listing_page_without_its_list_says_which_page_and_what_is_missing() {
        let mismatch = read(
            "<html><body></body></html>",
            "https://carswitch.com/uae/used-cars/search",
            None,
            &Names::default(),
        )
        .unwrap_err();

        assert_eq!(
            mismatch.to_string(),
            "https://carswitch.com/uae/used-cars/search no longer parses: a list of ads"
        );
    }
}
