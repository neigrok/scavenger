use order_content::offer::OfferSheet;
use scraper::Html;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use used_cars_actions::ad_page::{AdPage, offer_sheet};
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use web::Mismatch;

use crate::stock_page::{gearbox, selector};

// what the page's schema.org record of the car is kept of, as found. The seller's name and the photos are left out
const KEPT: [&str; 17] = [
    "name",
    "vehicleConfiguration",
    "vehicleModelDate",
    "mileageFromOdometer",
    "itemCondition",
    "description",
    "bodyType",
    "color",
    "vehicleInteriorColor",
    "fuelType",
    "vehicleEngine",
    "vehicleTransmission",
    "driveWheelConfiguration",
    "steeringPosition",
    "vehicleSeatingCapacity",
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
        .filter_map(|mut document| document["@graph"].as_array_mut().map(std::mem::take))
        .flatten()
        .find(|node| {
            node["@type"].as_array().is_some_and(|types| types.contains(&json!("Vehicle")))
        })
        .ok_or_else(|| Mismatch::new(url, "the car's record"))?;

    let vehicle: Vehicle = serde_json::from_value(content.clone())
        .map_err(|error| Mismatch::new(url, format!("the car's record: {error}")))?;

    let price = match vehicle.offers.price {
        Some(price) if vehicle.offers.availability.ends_with("/InStock") => price,
        Some(_) | None => return Ok(None),
    };

    let ad = vehicle.ad(listed, price)?;
    let name = format!("{} {} {}", ad.make().title(), ad.model().title(), ad.year());
    let offer = vehicle.offer(offer_sheet(&ad, now));

    Ok(Some(AdPage::new(
        ad,
        &name,
        vehicle.record(price, &content),
        offer,
    )))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vehicle {
    brand: Named,
    model: String,
    vehicle_model_date: String,
    vehicle_configuration: Option<String>,
    // a new car's page leaves its kilometres out of the record, though its card tells them
    mileage_from_odometer: Option<Mileage>,
    body_type: Option<String>,
    color: Option<String>,
    fuel_type: Option<String>,
    vehicle_transmission: Option<String>,
    #[serde(default)]
    additional_property: Vec<Property>,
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
struct Property {
    name: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Offer {
    price: Option<i64>,
    availability: String,
    available_at_or_from: Option<Place>,
    seller: Option<Seller>,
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

#[derive(Deserialize)]
struct Seller {
    #[serde(rename = "@type")]
    kind: String,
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

    fn offer(&self, sheet: OfferSheet) -> OfferSheet {
        let lowered = |text: &Option<String>| text.as_deref().map(str::to_lowercase);
        let seller = self.offers.seller.as_ref().map(|seller| match seller.kind.as_str() {
            "Person" => "owner",
            _ => "dealer",
        });

        sheet
            .with_text("trim", self.vehicle_configuration.as_deref())
            .with_text("specs", self.specs().map(str::to_lowercase).as_deref())
            .with_text("fuel", lowered(&self.fuel_type).as_deref())
            .with_text("body", lowered(&self.body_type).as_deref())
            .with_text(
                "transmission",
                lowered(&self.vehicle_transmission).as_deref(),
            )
            .with_text("colour", lowered(&self.color).as_deref())
            .with_text("seller_type", seller)
            .with_text("location", self.city())
    }

    fn record(&self, price: i64, content: &Value) -> String {
        let mut record = Map::new();
        record.insert("price".to_owned(), json!(price));
        record.insert("city".to_owned(), json!(self.city()));

        for key in KEPT {
            if let Some(value) = content.get(key).filter(|value| !value.is_null()) {
                record.insert(key.to_owned(), value.clone());
            }
        }

        Value::Object(record).to_string()
    }

    fn city(&self) -> Option<&str> {
        self.offers.available_at_or_from.as_ref()?.address.address_locality.as_deref()
    }

    fn specs(&self) -> Option<&str> {
        self.additional_property
            .iter()
            .find(|property| property.name == "Regional specs")
            .and_then(|property| property.value.as_str())
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use used_cars_domain::ad::ListingId;

    use super::*;

    fn graph(availability: &str) -> Value {
        json!({
            "@graph": [
                { "@type": "Organization", "name": "DubiCars" },
                {
                    "@type": ["Product", "Vehicle"],
                    "name": "Toyota Corolla XLI",
                    "description": "One owner",
                    "brand": { "name": "Toyota" },
                    "model": "Corolla",
                    "vehicleConfiguration": "XLI",
                    "vehicleModelDate": "2020",
                    "mileageFromOdometer": { "value": 60000, "unitCode": "KMT" },
                    "bodyType": "Sedan",
                    "color": "Silver",
                    "vehicleInteriorColor": "Black",
                    "fuelType": "Petrol",
                    "vehicleEngine": { "engineDisplacement": { "value": 2.0, "unitCode": "LTR" } },
                    "vehicleTransmission": "Automatic",
                    "driveWheelConfiguration": "https://schema.org/FrontWheelDriveConfiguration",
                    "additionalProperty": [{ "name": "Regional specs", "value": "GCC" }],
                    "offers": {
                        "price": 50000,
                        "priceCurrency": "AED",
                        "availability": format!("https://schema.org/{availability}"),
                        "availableAtOrFrom": { "address": { "addressLocality": "Dubai" } },
                        "seller": { "@type": "Person", "name": "John Doe" }
                    }
                }
            ]
        })
    }

    fn html(graph: &Value) -> String {
        format!("<html><script type=\"application/ld+json\">{graph}</script></html>")
    }

    fn listed() -> Ad {
        Ad::new(
            ListingId::new("1000"),
            "https://www.dubicars.com/2020-toyota-corolla-1000.html",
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
    fn a_cars_page_tells_the_car_without_its_sellers_name() {
        let now = datetime!(2026-12-26 10:00 UTC);

        let page = read(&html(&graph("InStock")), &listed(), now).unwrap().unwrap();

        let record = serde_json::from_str::<Value>(page.record()).unwrap();
        let offer = serde_json::from_str::<Value>(&page.offer().json()).unwrap();
        assert_eq!(page.name(), "Toyota Corolla 2020");
        assert_eq!(
            record,
            json!({
                "price": 50000,
                "city": "Dubai",
                "name": "Toyota Corolla XLI",
                "vehicleConfiguration": "XLI",
                "vehicleModelDate": "2020",
                "mileageFromOdometer": { "value": 60000, "unitCode": "KMT" },
                "description": "One owner",
                "bodyType": "Sedan",
                "color": "Silver",
                "vehicleInteriorColor": "Black",
                "fuelType": "Petrol",
                "vehicleEngine": { "engineDisplacement": { "value": 2.0, "unitCode": "LTR" } },
                "vehicleTransmission": "Automatic",
                "driveWheelConfiguration": "https://schema.org/FrontWheelDriveConfiguration",
                "additionalProperty": [{ "name": "Regional specs", "value": "GCC" }]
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
                    "seller_type": "owner",
                    "location": "Dubai"
                }
            })
        );
    }

    #[test]
    fn a_new_cars_page_whose_record_has_no_mileage_takes_the_listed_ones() {
        let mut graph = graph("InStock");
        let vehicle = graph["@graph"][1].as_object_mut().unwrap();
        vehicle.remove("mileageFromOdometer");
        vehicle.insert(
            "itemCondition".to_owned(),
            json!("https://schema.org/NewCondition"),
        );

        let listed = Ad::new(
            ListingId::new("1000"),
            "https://www.dubicars.com/2020-toyota-corolla-1000.html",
            None,
            Car::new(
                MakeSlug::new("toyota").unwrap(),
                ModelSlug::new("corolla").unwrap(),
                Year::new(2020),
                None,
                None,
            ),
            Kilometres::new(32),
            Aed::new(50000),
        );

        let page = read(&html(&graph), &listed, datetime!(2026-12-26 10:00 UTC)).unwrap().unwrap();

        assert_eq!(page.ad().km(), Kilometres::new(32));
    }

    #[test]
    fn a_sold_car_is_gone() {
        let now = datetime!(2026-12-26 10:00 UTC);

        let page = read(&html(&graph("SoldOut")), &listed(), now).unwrap();

        assert_eq!(page, None);
    }
}
