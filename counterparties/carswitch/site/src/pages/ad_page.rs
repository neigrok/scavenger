use scraper::Html;
use serde_json::{Map, Value};
use used_cars_actions::ad_page::AdPage;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission};
use used_cars_domain::catalogue::BodySlug;

use crate::names::Names;
use crate::pages::document::schema;
use crate::pages::offer_sheet::offer_sheet;
use crate::pages::venue::Venue;
use time::OffsetDateTime;
use web::Mismatch;
use web::flight::Rows;

const CAR: [&str; 23] = [
    "makeName",
    "modelName",
    "modelSeries",
    "year",
    "variant",
    "optionLevel",
    "mileage",
    "listingPrice",
    "bodyType",
    "color",
    "regionalSpecs",
    "engineSize",
    "cylinders",
    "fuelType",
    "transmission",
    "driveType",
    "noOfSeats",
    "cityName",
    "areaName",
    "listingType",
    "status",
    "carBadges",
    "firstPublishedOn",
];

const DETAILS: [&str; 25] = [
    "overallCondition",
    "isAccidented",
    "accidentDetail",
    "serviceHistory",
    "firstOwner",
    "noOfKeys",
    "currentlyFinanced",
    "airBagsCondition",
    "chassisCondition",
    "engineCondition",
    "gearBoxCondition",
    "roofType",
    "alloyRims",
    "rimSize",
    "warranty",
    "warrantyExpirationDate",
    "warrantyMileageLimit",
    "warrantyDetail",
    "serviceContract",
    "serviceContractExpirationDate",
    "serviceContractMileageLimit",
    "crossedPrice",
    "specialAboutCar",
    "registrationCityName",
    "classifiedWebLink",
];

// where carswitch.com keeps the pictures its pages name by id alone
const PHOTOS: &str = "https://d1esl34bhh6pms.cloudfront.net/cars/used/images/original";

const FAIR_VALUE: [&str; 3] = ["fairValue", "minFairValue", "maxFairValue"];

pub fn read(
    html: &str,
    url: &str,
    names: &Names,
    now: OffsetDateTime,
) -> Result<Option<AdPage>, Mismatch> {
    let page = Html::parse_document(html);
    let car_schema = schema(&page, "id-car-schema", "the car's schema", url)?;

    let embedded: Value = serde_json::from_str(&car_schema)
        .map_err(|error| Mismatch::new(url, format!("the car's schema: {error}")))?;

    let venue = Venue::of(url)?;

    let rows = Rows::new(html);
    let Some(shown) = rows.resolved().find_map(|value| container(&value, &venue.listing)) else {
        return Ok(None);
    };
    let Some(record) = record(&shown, url)? else {
        return Ok(None);
    };
    let photos = photos(&shown, &embedded);

    let price = price(&embedded).ok_or_else(|| Mismatch::new(url, "a price for the car"))?;
    let km = km(&embedded).ok_or_else(|| Mismatch::new(url, "a mileage for the car"))?;
    let name = embedded
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| Mismatch::new(url, "a name for the car"))?;

    if let Some(name) = text(&embedded, "brand") {
        names.learn_make(&venue.make, name);
    }

    if let Some(name) = embedded.get("model").and_then(Value::as_str) {
        names.learn_model(&venue.make, &venue.model, name);
    }

    let car = Car::new(
        venue.make,
        venue.model,
        venue.year,
        transmission(&embedded),
        body(&embedded),
    );

    let ad = Ad::new(
        venue.listing,
        url,
        Some(venue.city),
        car,
        Kilometres::new(km),
        Aed::new(price),
    );

    let offer = offer_sheet(&ad, &record, now);

    Ok(Some(
        AdPage::new(ad, name, record, offer).with_schema(car_schema).with_photos(photos),
    ))
}

// every picture of the ad's gallery, its cover first. What else may be attached to a car, such as a document, is left out.
// The schema names only the first ten, so it speaks for a page that shows no gallery
fn photos(shown: &Value, schema: &Value) -> Vec<String> {
    let attached = shown.get("carAttachments").and_then(Value::as_array);
    let gallery = attached
        .into_iter()
        .flatten()
        .filter(|attached| {
            let kind = attached.get("attachmentType").and_then(Value::as_str);
            let is_document = attached.get("documentKind").is_some_and(|kind| !kind.is_null());

            matches!(kind, Some("cover_image" | "gallery")) && !is_document
        })
        .filter_map(|attached| attached.get("url")?.as_str())
        .map(|id| format!("{PHOTOS}/{id}"))
        .collect::<Vec<_>>();
    if !gallery.is_empty() {
        return gallery;
    }

    let named = schema.get("image").and_then(Value::as_array);

    named.into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn record(shown: &Value, url: &str) -> Result<Option<String>, Mismatch> {
    let car = shown.get("car").ok_or_else(|| Mismatch::new(url, "the car in the record"))?;

    let status = car.get("status").and_then(Value::as_str);

    if status != Some("published") {
        return Ok(None);
    }

    let details = shown
        .get("carDetails")
        .filter(|details| details.is_object())
        .ok_or_else(|| Mismatch::new(url, "the car's details"))?;

    let mut record = Map::new();
    record.insert("car".to_owned(), cut(car, &CAR));
    record.insert("details".to_owned(), cut(details, &DETAILS));

    if let Some(features) = shown.get("carFeatures") {
        let flags = flags(features);

        if !flags.is_empty() {
            record.insert("features".to_owned(), Value::Object(flags));
        }
    }

    if let Some(fair) = details.get("fairValueObject").filter(|fair| fair.is_object()) {
        let fair = cut(fair, &FAIR_VALUE);

        if fair.as_object().is_some_and(|keys| !keys.is_empty()) {
            record.insert("fairValue".to_owned(), fair);
        }
    }

    let record = Value::Object(record);

    if let Some(reference) = dangling(&record) {
        return Err(Mismatch::new(
            url,
            format!("a reference in the record ({reference}) that leads nowhere"),
        ));
    }

    Ok(Some(record.to_string()))
}

fn dangling(value: &Value) -> Option<&str> {
    match value {
        Value::String(text) => {
            let id = text.strip_prefix('$')?;
            let row = !id.is_empty()
                && id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));

            if row { Some(text) } else { None }
        }
        Value::Array(items) => items.iter().find_map(dangling),
        Value::Object(map) => map.values().find_map(dangling),
        Value::Bool(_) | Value::Null | Value::Number(_) => None,
    }
}

fn number(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.replace(',', "").parse::<f64>().ok().map(|value| value as u64),
        Value::Array(_) | Value::Bool(_) | Value::Null | Value::Object(_) => None,
    }
}

fn cut(object: &Value, keys: &[&str]) -> Value {
    let mut kept = Map::new();

    for key in keys {
        if let Some(value) = object.get(*key) {
            kept.insert((*key).to_owned(), value.clone());
        }
    }

    Value::Object(kept)
}

fn flags(object: &Value) -> Map<String, Value> {
    object
        .as_object()
        .map(|map| {
            map.iter()
                .filter(|(_, value)| value.is_boolean())
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn price(car: &Value) -> Option<i64> {
    let offers = car.get("offers")?;

    let offer = match offers.as_array() {
        Some(offers) => offers.first()?,
        None => offers,
    };

    i64::try_from(number(offer.get("price"))?).ok()
}

fn km(car: &Value) -> Option<u32> {
    let mileage = car.get("mileageFromOdometer")?;
    let value = number(mileage.get("value"))?;

    u32::try_from(value).ok()
}

fn transmission(car: &Value) -> Option<Transmission> {
    match car.get("vehicleTransmission")?.as_str()? {
        "Automatic" => Some(Transmission::Automatic),
        "Manual" => Some(Transmission::Manual),
        _ => None,
    }
}

fn body(car: &Value) -> Option<BodySlug> {
    let written = car.get("bodyType")?.as_str()?;
    let slug = written.to_lowercase().replace(' ', "-");

    BodySlug::new(&slug).ok()
}

fn text<'a>(car: &'a Value, key: &str) -> Option<&'a str> {
    match car.get(key)? {
        Value::String(text) => Some(text),
        Value::Array(items) => items.first()?.get("name")?.as_str(),
        Value::Object(map) => map.get("name")?.as_str(),
        Value::Bool(_) | Value::Null | Value::Number(_) => None,
    }
}

fn container(value: &Value, listing: &ListingId) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if let Some(car) = map.get("car")
                && number(car.get("id")).is_some_and(|id| id.to_string() == listing.as_str())
                && map.contains_key("carDetails")
            {
                return Some(value.clone());
            }

            map.values().find_map(|child| container(child, listing))
        }
        Value::Array(items) => items.iter().find_map(|item| container(item, listing)),
        Value::Bool(_) | Value::Null | Value::Number(_) | Value::String(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use time::macros::datetime;

    use super::*;

    const URL: &str = "https://carswitch.com/dubai/used-car/lexus/gx460/2017/912717";

    fn car() -> Value {
        json!({
            "@context": "https://schema.org",
            "@type": ["Car", "Product"],
            "name": "Lexus GX460 2017 4.6",
            "brand": { "@type": "Brand", "name": "Lexus" },
            "model": "GX460",
            "vehicleModelDate": "2017",
            "bodyType": "SUV",
            "vehicleTransmission": "Automatic",
            "mileageFromOdometer": { "@type": "QuantitativeValue", "value": "163800", "unitCode": "KMT" },
            "offers": [{ "@type": "Offer", "price": "101000", "priceCurrency": "AED" }],
            "url": URL,
        })
    }

    fn page(car: &Value, record: &Value) -> String {
        let mut stream = String::new();
        stream.push_str(&format!("1:{record}\n"));
        stream.push_str("2:T4,note\n");

        let pushed = serde_json::to_string(&stream).unwrap_or_default();

        format!(
            r#"<html><body>
            <script type="application/ld+json" id="id-car-schema">{car}</script>
            <script>self.__next_f.push([1,{pushed}])</script>
            </body></html>"#
        )
    }

    fn record(status: &str, special: &str) -> Value {
        json!({
            "car": {
                "id": 912717,
                "makeName": "Lexus",
                "status": status,
                "vin": "BUYWITHCS00912717",
                "askingPrice": 95000,
            },
            "carDetails": {
                "carId": 912717,
                "overallCondition": "good_condition",
                "sellerNationality": "German",
                "specialAboutCar": special,
                "fairValueObject": {
                    "fairValue": 85000,
                    "minFairValue": 76500,
                    "maxFairValue": 93500,
                    "recentTransactions": [{ "carId": 755669 }],
                },
            },
            "carFeatures": {
                "carId": 912717,
                "id": 7,
                "carplay": true,
                "blindSpotMonitor": false,
            },
        })
    }

    fn field(record: &str, object: &str) -> Value {
        serde_json::from_str::<Value>(record)
            .unwrap_or_default()
            .get(object)
            .cloned()
            .unwrap_or_default()
    }

    fn now() -> OffsetDateTime {
        datetime!(2026-12-22 10:00 UTC)
    }

    #[test]
    fn a_cars_page_gives_the_car_and_the_record_cut_to_the_keys_the_counterparty_keeps() {
        let car = car();
        let html = page(&car, &record("published", "$2"));

        let page = read(&html, URL, &Names::default(), now()).unwrap().unwrap();
        let ad = page.ad();

        assert_eq!(page.schema(), Some(car.to_string().as_str()));
        assert_eq!(ad.price().amount(), 101000);
        assert_eq!(ad.km().value(), 163800);
        assert_eq!(ad.body(), Some(&BodySlug::new("suv").unwrap()));

        let record = page.record();

        assert_eq!(
            field(record, "car"),
            json!({ "makeName": "Lexus", "status": "published" })
        );
        assert_eq!(
            field(record, "details"),
            json!({ "overallCondition": "good_condition", "specialAboutCar": "note" })
        );
        assert_eq!(
            field(record, "features"),
            json!({ "carplay": true, "blindSpotMonitor": false })
        );
        assert_eq!(
            field(record, "fairValue"),
            json!({ "fairValue": 85000, "minFairValue": 76500, "maxFairValue": 93500 })
        );
    }

    #[test]
    fn a_car_s_photos_are_its_gallery_without_documents_or_else_those_its_schema_names() {
        let attached = |kind: &str, url: &str, document: Value| json!({ "attachmentType": kind, "url": url, "documentKind": document });
        let mut car = car();
        car["image"] = json!(["https://images.example.com/cover"]);
        let bare = record("published", "$2");
        let mut full = bare.clone();
        full["carAttachments"] = json!([
            attached("cover_image", "cover", Value::Null),
            attached("gallery", "seats", Value::Null),
            attached("gallery", "papers", json!("registration")),
            attached("report", "inspection", Value::Null),
        ]);

        let photos = |record: &Value| {
            let page = read(&page(&car, record), URL, &Names::default(), now()).unwrap().unwrap();

            page.photos().to_vec()
        };

        assert_eq!(
            photos(&full),
            [format!("{PHOTOS}/cover"), format!("{PHOTOS}/seats")]
        );
        assert_eq!(photos(&bare), ["https://images.example.com/cover"]);
    }

    #[test]
    fn an_ad_that_is_no_longer_published_is_gone() {
        let html = page(&car(), &record("delisted", "$2"));

        assert!(read(&html, URL, &Names::default(), now()).unwrap().is_none());
    }

    #[test]
    fn a_record_without_its_details_names_the_page_and_the_field() {
        let mut record = record("published", "$2");
        record["carDetails"] = Value::Null;

        let mismatch = read(&page(&car(), &record), URL, &Names::default(), now()).unwrap_err();

        assert_eq!(
            mismatch.to_string(),
            format!("{URL} no longer parses: the car's details")
        );
    }

    #[test]
    fn a_reference_that_leads_nowhere_names_the_page_and_the_reference() {
        let html = page(&car(), &record("published", "$9"));

        let mismatch = read(&html, URL, &Names::default(), now()).unwrap_err();

        assert_eq!(
            mismatch.to_string(),
            format!("{URL} no longer parses: a reference in the record ($9) that leads nowhere")
        );
    }

    #[test]
    fn features_and_fair_value_are_left_out_when_an_ad_has_none() {
        let mut record = record("published", "$2");
        record["carFeatures"] = Value::Null;
        record["carDetails"]["fairValueObject"] = Value::Null;

        let page = read(&page(&car(), &record), URL, &Names::default(), now()).unwrap().unwrap();
        let kept: Value = serde_json::from_str(page.record()).unwrap_or_default();

        assert!(kept.get("features").is_none());
        assert!(kept.get("fairValue").is_none());
    }
}
