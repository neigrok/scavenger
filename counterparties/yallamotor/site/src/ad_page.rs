use std::collections::BTreeMap;

use order_content::offer::OfferSheet;
use scraper::{ElementRef, Html};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use used_cars_actions::ad_page::{AdPage, offer_sheet};
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use web::Mismatch;

use crate::stock_page::{gearbox, selector};

// what the page's schema.org record of the car is kept of, as found. The photos and the seller are left out
const KEPT: [&str; 12] = [
    "name",
    "vehicleModelDate",
    "mileageFromOdometer",
    "itemCondition",
    "bodyType",
    "color",
    "fuelType",
    "vehicleTransmission",
    "driveWheelConfiguration",
    "vehicleEngine",
    "numberOfDoors",
    "additionalProperty",
];

// none for a car that is no longer for sale at a price
pub fn read(html: &str, listed: &Ad, now: OffsetDateTime) -> Result<Option<AdPage>, Mismatch> {
    let url = listed.url();
    let page = Html::parse_document(html);
    let script = selector("script[type='application/ld+json']", url)?;

    let content = page
        .select(&script)
        .filter_map(|script| serde_json::from_str::<Value>(&script.inner_html()).ok())
        .find(is_car)
        .ok_or_else(|| Mismatch::new(url, "the car's record"))?;

    let vehicle: Vehicle = serde_json::from_value(content.clone())
        .map_err(|error| Mismatch::new(url, format!("the car's record: {error}")))?;

    let price = match vehicle.offers.price {
        Some(price) if price > 0 && vehicle.offers.availability.ends_with("/InStock") => price,
        Some(_) | None => return Ok(None),
    };

    let ad = vehicle.ad(listed, price)?;
    let trim = trim(
        &vehicle.name,
        &vehicle.brand.name,
        &vehicle.model,
        ad.year().value(),
    );
    let description = description(&page, url)?;
    let features = features(&page, url)?;
    let highlights = highlights(&page, url)?;
    let seller_type = if is_dealer(&page, url)? {
        "dealer"
    } else {
        "owner"
    };
    let name = format!("{} {} {}", ad.make().title(), ad.model().title(), ad.year());
    let offer = vehicle.offer(
        offer_sheet(&ad, now),
        trim.as_deref(),
        &features,
        &highlights,
        seller_type,
    );
    let record = vehicle.record(
        price,
        &content,
        &description,
        trim.as_deref(),
        &features,
        &highlights,
    );

    Ok(Some(AdPage::new(ad, &name, record, offer)))
}

fn is_car(content: &Value) -> bool {
    match content.get("@type") {
        Some(Value::String(kind)) => kind == "Car" || kind == "Vehicle",
        Some(Value::Array(kinds)) => {
            kinds.iter().filter_map(Value::as_str).any(|kind| kind == "Car" || kind == "Vehicle")
        }
        Some(_) | None => false,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vehicle {
    name: String,
    brand: Named,
    model: String,
    vehicle_model_date: String,
    body_type: Option<String>,
    color: Option<String>,
    fuel_type: Option<String>,
    vehicle_transmission: Option<String>,
    mileage_from_odometer: Option<Mileage>,
    offers: Offer,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Mileage {
    value: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Offer {
    price: Option<i64>,
    availability: String,
    available_at_or_from: Option<Place>,
}

#[derive(Deserialize)]
struct Place {
    address: Address,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Address {
    address_locality: Option<String>,
}

impl Vehicle {
    fn ad(&self, listed: &Ad, price: i64) -> Result<Ad, Mismatch> {
        let url = listed.url();
        let unread = |what: String| Mismatch::new(url, what);

        let make =
            MakeSlug::from_name(&self.brand.name).map_err(|error| unread(error.to_string()))?;
        let model = ModelSlug::from_name(&self.model).map_err(|error| unread(error.to_string()))?;
        let year = self
            .vehicle_model_date
            .parse::<u16>()
            .map_err(|error| unread(format!("a year of {}: {error}", self.vehicle_model_date)))?;

        let city = self.city().and_then(|city| CitySlug::from_name(city).ok());
        let transmission = self.vehicle_transmission.as_deref().and_then(gearbox);
        let body = self.body_type.as_deref().and_then(|body| BodySlug::from_name(body).ok());
        let km = self
            .mileage_from_odometer
            .as_ref()
            .map_or(listed.km(), |mileage| Kilometres::new(mileage.value));

        Ok(Ad::new(
            listed.listing().clone(),
            url,
            city,
            Car::new(make, model, Year::new(year), transmission, body),
            km,
            Aed::new(price),
        ))
    }

    fn offer(
        &self,
        sheet: OfferSheet,
        trim: Option<&str>,
        features: &[String],
        highlights: &BTreeMap<String, String>,
        seller_type: &str,
    ) -> OfferSheet {
        let lowered = |text: &Option<String>| text.as_deref().map(str::to_lowercase);
        let specs = highlights
            .get("Regional Specs")
            .map(|told| normalised_specs(told))
            .filter(|specs| specs != "not available");
        let accidents = accidents(highlights.get("Accident History").map(String::as_str));
        let warranty = warranty(highlights.get("Warranty").map(String::as_str));
        let fuel = lowered(&self.fuel_type);
        let body = lowered(&self.body_type);
        let transmission = lowered(&self.vehicle_transmission);
        let colour = lowered(&self.color);

        let sheet = sheet
            .with_text("trim", trim)
            .with_text("specs", specs.as_deref())
            .with_text("fuel", fuel.as_deref())
            .with_text("body", body.as_deref())
            .with_text("transmission", transmission.as_deref())
            .with_text("colour", colour.as_deref())
            .with_text("accidents", accidents)
            .with_flag("warranty", warranty)
            .with_text("seller_type", Some(seller_type))
            .with_text("location", self.city());

        features.iter().fold(sheet, |sheet, feature| sheet.with_flag(feature, Some(true)))
    }

    fn record(
        &self,
        price: i64,
        content: &Value,
        description: &str,
        trim: Option<&str>,
        features: &[String],
        highlights: &BTreeMap<String, String>,
    ) -> String {
        let mut record = Map::new();
        record.insert("price".to_owned(), json!(price));
        record.insert("city".to_owned(), json!(self.city()));
        record.insert("description".to_owned(), json!(description));

        if let Some(trim) = trim {
            record.insert("trim".to_owned(), json!(trim));
        }

        for key in KEPT {
            if let Some(value) = content.get(key).filter(|value| !value.is_null()) {
                record.insert(key.to_owned(), value.clone());
            }
        }

        for (name, label) in [
            ("regionalSpecs", "Regional Specs"),
            ("serviceHistory", "Service History"),
            ("accidentHistory", "Accident History"),
            ("warranty", "Warranty"),
        ] {
            if let Some(value) = highlights.get(label) {
                record.insert(name.to_owned(), json!(value));
            }
        }

        record.insert("features".to_owned(), json!(features));

        Value::Object(record).to_string()
    }

    fn city(&self) -> Option<&str> {
        self.offers.available_at_or_from.as_ref()?.address.address_locality.as_deref()
    }
}

fn description(page: &Html, url: &str) -> Result<String, Mismatch> {
    let cards = selector("div[data-slot='card']", url)?;
    let title = selector("div[data-slot='card-title']", url)?;
    let section = selector(".seo-section", url)?;

    let is_description = |card: &ElementRef| {
        card.select(&title).any(|title| title.text().collect::<String>().trim() == "Description")
    };
    let card = page
        .select(&cards)
        .find(is_description)
        .ok_or_else(|| Mismatch::new(url, "the seller's description"))?;
    let written =
        card.select(&section).next().ok_or_else(|| Mismatch::new(url, "the seller's words"))?;

    Ok(
        written
            .text()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn features(page: &Html, url: &str) -> Result<Vec<String>, Mismatch> {
    let feature = selector("#features-panel span[title]", url)?;

    Ok(page
        .select(&feature)
        .filter_map(|feature| feature.attr("title"))
        .map(str::trim)
        .filter(|feature| !feature.is_empty())
        .map(str::to_owned)
        .collect())
}

fn highlights(page: &Html, url: &str) -> Result<BTreeMap<String, String>, Mismatch> {
    let label = selector("#highlights-panel div.mb-1[title]", url)?;
    let value = selector("#highlights-panel div[title]", url)?;
    let mut found = BTreeMap::new();

    for label in page.select(&label) {
        let Some(name) = label.attr("title") else {
            continue;
        };
        let parent = label
            .parent()
            .and_then(ElementRef::wrap)
            .ok_or_else(|| Mismatch::new(url, format!("the value of {name}")))?;
        let value = parent
            .select(&value)
            .filter_map(|value| value.attr("title"))
            .nth(1)
            .ok_or_else(|| Mismatch::new(url, format!("the value of {name}")))?;

        found.insert(name.trim().to_owned(), value.trim().to_owned());
    }

    Ok(found)
}

fn is_dealer(page: &Html, url: &str) -> Result<bool, Mismatch> {
    let link = selector("a[href^='/auto-companies/']", url)?;

    Ok(page
        .select(&link)
        .filter_map(|link| link.attr("href"))
        .filter_map(|href| href.strip_prefix("/auto-companies/"))
        .any(|rest| !rest.is_empty() && !rest.starts_with("search")))
}

fn trim(name: &str, make: &str, model: &str, year: u16) -> Option<String> {
    let name = name.strip_prefix("Used ").unwrap_or(name);
    let name = name.strip_suffix(&format!(" {year}")).unwrap_or(name).trim();
    let prefix = format!("{make} {model}");
    let head = name.get(..prefix.len())?;

    if !head.eq_ignore_ascii_case(&prefix) {
        return None;
    }

    let rest = name.get(prefix.len()..)?.trim();

    (!rest.is_empty()).then(|| rest.to_owned())
}

fn normalised_specs(told: &str) -> String {
    let lower = told.trim().to_lowercase();

    lower.strip_suffix(" specs").unwrap_or(&lower).to_owned()
}

fn accidents(told: Option<&str>) -> Option<&'static str> {
    match told? {
        "No accidents" => Some("none"),
        "Minor scratches" | "Minor accident" => Some("minor"),
        "Major accident" => Some("serious"),
        _ => None,
    }
}

fn warranty(told: Option<&str>) -> Option<bool> {
    match told? {
        "Under warranty" | "Yes" => Some(true),
        "No" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use used_cars_domain::ad::ListingId;

    use super::*;

    fn html(availability: &str, dealer: bool) -> String {
        let car = json!({
            "@context": "https://schema.org",
            "@type": ["Product", "Car"],
            "name": "Used Toyota Corolla XLI 2020",
            "brand": { "name": "Toyota" },
            "model": "Corolla",
            "vehicleModelDate": "2020",
            "description": "Used Toyota Corolla 2020 for sale in Dubai",
            "bodyType": "Sedan",
            "color": "Silver",
            "fuelType": "Petrol",
            "vehicleTransmission": "Automatic",
            "mileageFromOdometer": { "value": 60000, "unitCode": "KMT" },
            "vehicleEngine": { "engineDisplacement": { "value": 2000 } },
            "numberOfDoors": { "value": 4 },
            "itemCondition": "https://schema.org/UsedCondition",
            "offers": {
                "price": 50000,
                "priceCurrency": "AED",
                "availability": format!("https://schema.org/{availability}"),
                "availableAtOrFrom": { "address": { "addressLocality": "Dubai" } }
            }
        });
        let seller = if dealer {
            r#"<a href="/auto-companies/john-doe-motors-1">View Seller Profile</a>"#
        } else {
            r#"<a href="/auto-companies/search">Dealers</a>"#
        };

        format!(
            r#"<html><body>
            <script type="application/ld+json">{car}</script>
            <div id="highlights-panel">
                <div><div class="mb-1 text-sm" title="Regional Specs">Regional Specs</div><div class="text-base font-semibold" title="GCC Specs">GCC Specs</div></div>
                <div><div class="mb-1 text-sm" title="Service History">Service History</div><div class="text-base font-semibold" title="Available">Available</div></div>
                <div><div class="mb-1 text-sm" title="Warranty">Warranty</div><div class="text-base font-semibold" title="Not available">Not available</div></div>
                <div><div class="mb-1 text-sm" title="Accident History">Accident History</div><div class="text-base font-semibold" title="No accidents">No accidents</div></div>
            </div>
            <div id="features-panel">
                <span class="text-base capitalize" title="ABS Anti-Lock Brake System">ABS Anti-Lock Brake System</span>
                <span class="text-base capitalize" title="Sunroof">Sunroof</span>
            </div>
            <div data-slot="card">
                <div data-slot="card-title">Description</div>
                <div data-slot="card-content"><div class="seo-section">One owner<br />Full service history</div></div>
            </div>
            {seller}
            </body></html>"#
        )
    }

    fn listed() -> Ad {
        Ad::new(
            ListingId::new("1000"),
            "https://uae.yallamotor.com/used-cars/toyota/corolla/2020/used-toyota-corolla-2020-dubai-1000",
            None,
            Car::new(
                MakeSlug::new("toyota").unwrap(),
                ModelSlug::new("corolla").unwrap(),
                Year::new(2020),
                None,
                None,
            ),
            Kilometres::new(60000),
            Aed::new(50000),
        )
    }

    #[test]
    fn a_cars_page_tells_the_car_its_words_features_and_history() {
        let now = datetime!(2026-12-26 10:00 UTC);

        let page = read(&html("InStock", true), &listed(), now).unwrap().unwrap();

        let record = serde_json::from_str::<Value>(page.record()).unwrap();
        let offer = serde_json::from_str::<Value>(&page.offer().json()).unwrap();
        assert_eq!(page.name(), "Toyota Corolla 2020");
        assert_eq!(
            record,
            json!({
                "price": 50000,
                "city": "Dubai",
                "trim": "XLI",
                "description": "One owner\nFull service history",
                "name": "Used Toyota Corolla XLI 2020",
                "vehicleModelDate": "2020",
                "mileageFromOdometer": { "value": 60000, "unitCode": "KMT" },
                "itemCondition": "https://schema.org/UsedCondition",
                "bodyType": "Sedan",
                "color": "Silver",
                "fuelType": "Petrol",
                "vehicleTransmission": "Automatic",
                "vehicleEngine": { "engineDisplacement": { "value": 2000 } },
                "numberOfDoors": { "value": 4 },
                "regionalSpecs": "GCC Specs",
                "serviceHistory": "Available",
                "accidentHistory": "No accidents",
                "warranty": "Not available",
                "features": ["ABS Anti-Lock Brake System", "Sunroof"]
            })
        );
        assert_eq!(
            offer,
            json!({
                "price": { "amount": "50000", "currency": "AED" },
                "attributes": {
                    "kind": "Toyota Corolla",
                    "trim": "XLI",
                    "year": 2020,
                    "km": 60000,
                    "km_a_year": 10000,
                    "specs": "gcc",
                    "fuel": "petrol",
                    "body": "sedan",
                    "transmission": "automatic",
                    "colour": "silver",
                    "accidents": "none",
                    "seller_type": "dealer",
                    "location": "Dubai",
                    "abs_anti_lock_brake_system": true,
                    "sunroof": true
                }
            })
        );
    }

    #[test]
    fn a_sold_car_is_gone_and_a_private_sellers_ad_is_an_owners() {
        let now = datetime!(2026-12-26 10:00 UTC);

        let sold = read(&html("SoldOut", false), &listed(), now).unwrap();
        let page = read(&html("InStock", false), &listed(), now).unwrap().unwrap();
        let offer = serde_json::from_str::<Value>(&page.offer().json()).unwrap();

        assert_eq!(sold, None);
        assert_eq!(offer["attributes"]["seller_type"], "owner");
    }
}
