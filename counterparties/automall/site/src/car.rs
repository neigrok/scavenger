use order_content::offer::OfferSheet;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use used_cars_actions::ad_page::{AdPage, offer_sheet};
use used_cars_domain::ad::{Ad, ListingId};
use web::Mismatch;

use crate::stock::Vehicle;

// what the record of a car is kept of, as found, each by the name it goes under. Where the car stands is left out: the
// site tells it as a code
const KEPT: [&str; 14] = [
    "make",
    "model",
    "modelYear",
    "modelGrade",
    "trimName",
    "odometer",
    "bodyType",
    "transmissionType",
    "engineCapacity",
    "fuelType",
    "finalDrive",
    "exteriorColoursValue",
    "interiorColoursValue",
    "trimType",
];

// where the car's page is for people, and where its record is
pub fn page_address(listing: &ListingId) -> String {
    format!("https://www.automall.ae/en/used-cars-shop/details/{listing}")
}

pub fn address(listing: &ListingId) -> String {
    format!("https://www.automall.ae/bff/vehicles/{listing}")
}

// none for a car somebody has reserved
pub fn read(body: &[u8], url: &str, now: OffsetDateTime) -> Result<Option<AdPage>, Mismatch> {
    let unread = |error: serde_json::Error| Mismatch::new(url, format!("a car's record: {error}"));

    let content: Value = serde_json::from_slice(body).map_err(unread)?;
    let record: Record = serde_json::from_value(content.clone()).map_err(unread)?;
    let vehicle: Vehicle = serde_json::from_value(content.clone()).map_err(unread)?;

    if record.vehicle_status != "AV" || vehicle.is_commercial() {
        return Ok(None);
    }

    let ad = vehicle.with_price(record.grade_price.price).ad(url)?;
    let name = format!("{} {} {}", ad.make().title(), ad.model().title(), ad.year());
    let offer = record.offer(&ad, now);

    Ok(Some(AdPage::new(ad, &name, record.json(&content), offer)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    vehicle_status: String,
    grade_price: GradePrice,
    model_grade: Option<String>,
    body_type: Option<String>,
    fuel_type: Option<String>,
    exterior_colours_value: Option<String>,
    #[serde(default)]
    attributes: Vec<Attribute>,
}

#[derive(Deserialize)]
struct GradePrice {
    price: f64,
}

#[derive(Deserialize)]
struct Attribute {
    code: String,
    #[serde(default)]
    value: Value,
}

impl Record {
    fn offer(&self, ad: &Ad, now: OffsetDateTime) -> OfferSheet {
        let lowered = |text: &Option<String>| text.as_deref().map(str::to_lowercase);

        let sheet = offer_sheet(ad, now)
            .with_text("trim", self.model_grade.as_deref())
            .with_text("specs", self.specs().map(str::to_lowercase).as_deref())
            .with_text("fuel", lowered(&self.fuel_type).as_deref())
            .with_text("body", lowered(&self.body_type).as_deref())
            .with_text("transmission", ad.transmission().map(|gear| gear.named()))
            .with_text("colour", lowered(&self.exterior_colours_value).as_deref())
            .with_flag("warranty", self.warranty().map(|_| true))
            .with_text("seller_type", Some("dealer"));

        self.features().iter().fold(sheet, |sheet, feature| sheet.with_flag(feature, Some(true)))
    }

    fn json(&self, content: &Value) -> String {
        let mut record = Map::new();
        record.insert("price".to_owned(), json!(self.grade_price.price));

        for key in KEPT {
            if let Some(value) = content.get(key).filter(|value| !value.is_null()) {
                record.insert(key.to_owned(), value.clone());
            }
        }

        record.insert("specs".to_owned(), json!(self.specs()));
        record.insert("warranty".to_owned(), json!(self.warranty()));
        record.insert("features".to_owned(), json!(self.features()));

        Value::Object(record).to_string()
    }

    fn specs(&self) -> Option<&str> {
        self.attribute("auto_sap_spec_region").and_then(Value::as_str)
    }

    // "1 YR/20,000 KMS WARRANTY"
    fn warranty(&self) -> Option<&str> {
        self.attribute("auto_sap_warranty")
            .and_then(Value::as_str)
            .filter(|warranty| warranty.chars().any(|letter| letter.is_ascii_digit()))
    }

    fn features(&self) -> Vec<&str> {
        [
            "auto_sap_key_features",
            "auto_sap_exterior",
            "auto_sap_interior",
            "auto_sap_safety",
            "auto_sap_audio_entertainment",
        ]
        .into_iter()
        .filter_map(|code| self.attribute(code))
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
        .collect()
    }

    fn attribute(&self, code: &str) -> Option<&Value> {
        self.attributes
            .iter()
            .find(|attribute| attribute.code == code)
            .map(|attribute| &attribute.value)
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn corolla(status: &str) -> Vec<u8> {
        json!({
            "id": "CAR1",
            "make": "TOYOTA",
            "model": "COROLLA",
            "modelYear": "2020",
            "modelGrade": "XLI",
            "odometer": "60000",
            "bodyType": "SEDAN",
            "transmissionType": "CVT",
            "fuelType": "PETROL",
            "vehicleStatus": status,
            "vehicleUsage": "01",
            "vehicleLocation": "A100",
            "gradePrice": { "price": 50000 },
            "attributes": [
                { "code": "auto_sap_spec_region", "value": "GCC" },
                { "code": "auto_sap_warranty", "value": "1 YR/20,000 KMS WARRANTY" },
                { "code": "auto_sap_safety", "value": ["REAR CAMERA"] },
                { "code": "auto_used_car_image1", "value": "https://example.com/1.jpg" }
            ]
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn a_cars_record_tells_its_warranty_specs_and_equipment() {
        let now = datetime!(2026-12-26 10:00 UTC);

        let page = read(&corolla("AV"), "car", now).unwrap().unwrap();

        let record = serde_json::from_str::<Value>(page.record()).unwrap();
        let offer = serde_json::from_str::<Value>(&page.offer().json()).unwrap();
        assert_eq!(page.name(), "Toyota Corolla 2020");
        assert_eq!(
            record,
            json!({
                "price": 50000.0,
                "make": "TOYOTA",
                "model": "COROLLA",
                "modelYear": "2020",
                "modelGrade": "XLI",
                "odometer": "60000",
                "bodyType": "SEDAN",
                "transmissionType": "CVT",
                "fuelType": "PETROL",
                "specs": "GCC",
                "warranty": "1 YR/20,000 KMS WARRANTY",
                "features": ["REAR CAMERA"]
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
                    "warranty": true,
                    "seller_type": "dealer",
                    "rear_camera": true
                }
            })
        );
    }

    #[test]
    fn a_reserved_car_is_gone() {
        let page = read(&corolla("CT"), "car", datetime!(2026-12-26 10:00 UTC)).unwrap();

        assert_eq!(page, None);
    }
}
