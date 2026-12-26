use order_content::offer::OfferSheet;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use used_cars_actions::ad_page::{AdPage, offer_sheet};
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use web::Mismatch;

use crate::stock_page::gearbox;

// what the page's record of the car is kept of, as found. Its VIN, its photos and Cars24's own business are left out
const KEPT: [&str; 26] = [
    "make",
    "model",
    "year",
    "variant",
    "optionsType",
    "price",
    "odometerReading",
    "accidentFree",
    "specs",
    "ownerNumber",
    "bodyType",
    "color",
    "interiorTrimType",
    "fuelType",
    "engineSize",
    "noOfCylinders",
    "transmissionType",
    "driveType",
    "assortmentCategory",
    "inspectedAt",
    "serviceHistory",
    "lastServiceDate",
    "manufactureWarranty",
    "serviceContract",
    "isComingSoon",
    "isReturnApplicable",
];

const STATE: &str = "window.__PRELOADED_STATE__ =";

// none for a car that is booked or taken down, whose page stays up
pub fn read(html: &str, url: &str, now: OffsetDateTime) -> Result<Option<AdPage>, Mismatch> {
    let (_, state) =
        html.split_once(STATE).ok_or_else(|| Mismatch::new(url, "the page's state"))?;

    let mut state = serde_json::Deserializer::from_str(state).into_iter::<Value>();
    let mut state = match state.next() {
        Some(Ok(state)) => state,
        Some(Err(error)) => return Err(Mismatch::new(url, format!("the page's state: {error}"))),
        None => return Err(Mismatch::new(url, "anything in the page's state")),
    };

    let content = state["carDetails"]["content"].take();
    let page: Page = serde_json::from_value(content.clone())
        .map_err(|error| Mismatch::new(url, format!("the car's details: {error}")))?;

    if page.booked || !page.listing_active {
        return Ok(None);
    }

    let ad = page.ad(url)?;
    let name = format!("{} {} {}", ad.make().title(), ad.model().title(), ad.year());
    let offer = page.offer(offer_sheet(&ad, now));

    Ok(Some(AdPage::new(ad, &name, page.record(&content), offer)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    appointment_id: String,
    make: String,
    model: String,
    year: String,
    price: i64,
    odometer_reading: u32,
    booked: bool,
    listing_active: bool,
    variant: Option<String>,
    body_type: Option<String>,
    transmission_type: Option<String>,
    fuel_type: Option<String>,
    color: Option<String>,
    specs: Option<String>,
    parent_hub_location: Option<Hub>,
    accident_free: Option<String>,
    assortment_category: Option<String>,
    inspected_at: Option<String>,
    #[serde(default)]
    is_coming_soon: bool,
    warranty_duration: Option<String>,
    warranty_duration_kms: Option<u32>,
    manufacture_warranty: Option<ManufacturerWarranty>,
    inspection_report: Option<Vec<Inspected>>,
    all_features: Option<Vec<FeatureGroup>>,
}

// where the car can be seen, "Millennium Place Hotel Barsha, Dubai". The page's own `city` may be another: a car Cars24
// bought in Sharjah stands in Dubai
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hub {
    location_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManufacturerWarranty {
    warranty_date: Option<String>,
}

// a part of the car the inspector looked at, and the parts it is made of
#[derive(Deserialize)]
struct Inspected {
    title: String,
    #[serde(default)]
    error: Option<Vec<String>>,
    #[serde(default)]
    child: Option<Vec<Inspected>>,
}

impl Inspected {
    fn faults(&self) -> Vec<String> {
        let own = self.error.iter().flatten().map(|fault| format!("{}: {fault}", self.title));
        let parts = self.child.iter().flatten().flat_map(Inspected::faults);

        own.chain(parts).collect()
    }
}

#[derive(Deserialize)]
struct FeatureGroup {
    #[serde(default)]
    specs: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    name: String,
}

impl Page {
    fn city(&self) -> Option<&str> {
        let place = self.parent_hub_location.as_ref()?.location_name.as_deref()?;

        place.rsplit(", ").next()
    }

    fn ad(&self, url: &str) -> Result<Ad, Mismatch> {
        let unread = |what: String| Mismatch::new(url, what);

        let make = MakeSlug::from_name(&self.make).map_err(|error| unread(error.to_string()))?;
        let model = ModelSlug::from_name(&self.model).map_err(|error| unread(error.to_string()))?;
        let year = self
            .year
            .parse::<u16>()
            .map_err(|error| unread(format!("a year of {}: {error}", self.year)))?;

        let transmission = self.transmission_type.as_deref().and_then(gearbox);
        let body = self.body_type.as_deref().and_then(|body| BodySlug::from_name(body).ok());

        let city = self.city().and_then(|city| CitySlug::from_name(city).ok());

        Ok(Ad::new(
            ListingId::new(&self.appointment_id),
            url,
            city,
            Car::new(make, model, Year::new(year), transmission, body),
            Kilometres::new(self.odometer_reading),
            Aed::new(self.price),
        ))
    }

    fn offer(&self, sheet: OfferSheet) -> OfferSheet {
        let accidents = match self.accident_free.as_deref() {
            Some("Accident Free" | "No Accident") => Some("none"),
            Some("Minor Accident") => Some("minor"),
            Some(told) if told.ends_with(" Accident") => Some("serious"),
            Some(_) | None => None,
        };
        let under_warranty = self
            .manufacture_warranty
            .as_ref()
            .and_then(|warranty| warranty.warranty_date.as_ref())
            .map(|_| true);

        let sheet = sheet
            .with_text("trim", self.variant.as_deref())
            .with_text(
                "specs",
                self.specs.as_deref().map(str::to_lowercase).as_deref(),
            )
            .with_text(
                "fuel",
                self.fuel_type.as_deref().map(str::to_lowercase).as_deref(),
            )
            .with_text(
                "body",
                self.body_type.as_deref().map(str::to_lowercase).as_deref(),
            )
            .with_text(
                "transmission",
                self.transmission_type.as_deref().map(str::to_lowercase).as_deref(),
            )
            .with_text("colour", self.color.as_deref())
            .with_text("accidents", accidents)
            .with_text(
                "seller_type",
                Some(if self.is_private() { "owner" } else { "dealer" }),
            )
            .with_flag("inspected", self.inspected_at.as_ref().map(|_| true))
            .with_flag("manufacturer_warranty", under_warranty)
            .with_flag("coming_soon", self.is_coming_soon.then_some(true))
            .with_text("location", self.city());

        self.features().iter().fold(sheet, |sheet, feature| sheet.with_flag(feature, Some(true)))
    }

    // what a buyer weighs first comes first: a reader may take only the start of it
    fn record(&self, content: &Value) -> String {
        let mut record = Map::new();

        for key in KEPT {
            if let Some(value) = content.get(key).filter(|value| !value.is_null()) {
                record.insert(key.to_owned(), value.clone());
            }
        }

        // an owner's ad has Cars24's own warranty written on it too, which doesn't come with the car
        if !self.is_private()
            && let Some(months) = &self.warranty_duration
        {
            let warranty = json!({ "months": months, "km": self.warranty_duration_kms });
            record.insert("cars24Warranty".to_owned(), warranty);
        }

        let faults =
            self.inspection_report.iter().flatten().flat_map(Inspected::faults).collect::<Vec<_>>();

        record.insert("inspectionFaults".to_owned(), json!(faults));
        record.insert("features".to_owned(), json!(self.features()));

        Value::Object(record).to_string()
    }

    fn features(&self) -> Vec<&str> {
        self.all_features
            .iter()
            .flatten()
            .flat_map(|group| &group.specs)
            .map(|feature| feature.name.as_str())
            .collect()
    }

    fn is_private(&self) -> bool {
        self.assortment_category.as_deref() == Some("PRIVATE_SELLER")
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn html(content: &Value) -> String {
        let state = json!({ "user": {}, "carDetails": { "content": content } });

        format!("<html><script>window.__PRELOADED_STATE__ = {state};</script></html>")
    }

    fn corolla() -> Value {
        json!({
            "appointmentId": "1000",
            "vin": "SECRETVIN",
            "make": "TOYOTA",
            "model": "COROLLA",
            "year": "2020",
            "variant": "SE",
            "price": 50000,
            "odometerReading": 60000,
            "booked": false,
            "listingActive": true,
            "bodyType": "SEDAN",
            "transmissionType": "Automatic",
            "specs": "GCC",
            "city": "Sharjah",
            "parentHubLocation": { "locationName": "Test Hotel, Dubai" },
            "accidentFree": "Minor Accident",
            "assortmentCategory": "PRIME",
            "inspectedAt": "2026-11-20T10:00:00Z",
            "warrantyDuration": "3",
            "warrantyDurationKms": 5000,
            "manufactureWarranty": { "warrantyKm": null, "warrantyDate": null },
            "inspectionReport": [{
                "title": "Exterior",
                "child": [
                    {
                        "title": "Doors condition",
                        "error": [],
                        "child": [{ "title": "Front right door", "error": ["Panel: Fully Repainted"] }]
                    },
                    { "title": "Grill Condition", "error": ["Fully Repainted"] }
                ]
            }],
            "allFeatures": [{ "specs": [{ "name": "Rear Camera" }] }]
        })
    }

    #[test]
    fn a_cars_page_tells_its_faults_and_what_it_has_without_its_vin() {
        let url = "https://www.cars24.ae/buy-used-toyota-corolla-2020-cars-dubai-1000/";

        let page = read(&html(&corolla()), url, datetime!(2026-12-26 10:00 UTC)).unwrap().unwrap();

        let record = serde_json::from_str::<Value>(page.record()).unwrap();
        let offer = serde_json::from_str::<Value>(&page.offer().json()).unwrap();
        assert_eq!(page.name(), "Toyota Corolla 2020");
        assert_eq!(
            record,
            json!({
                "make": "TOYOTA",
                "model": "COROLLA",
                "year": "2020",
                "variant": "SE",
                "price": 50000,
                "odometerReading": 60000,
                "accidentFree": "Minor Accident",
                "specs": "GCC",
                "bodyType": "SEDAN",
                "transmissionType": "Automatic",
                "assortmentCategory": "PRIME",
                "inspectedAt": "2026-11-20T10:00:00Z",
                "manufactureWarranty": { "warrantyKm": null, "warrantyDate": null },
                "cars24Warranty": { "months": "3", "km": 5000 },
                "inspectionFaults": [
                    "Front right door: Panel: Fully Repainted",
                    "Grill Condition: Fully Repainted"
                ],
                "features": ["Rear Camera"]
            })
        );
        assert_eq!(
            offer,
            json!({
                "price": { "amount": "50000", "currency": "AED" },
                "attributes": {
                    "kind": "Toyota Corolla",
                    "trim": "SE",
                    "year": 2020,
                    "km": 60000,
                    "km_a_year": 10000,
                    "specs": "gcc",
                    "body": "sedan",
                    "transmission": "automatic",
                    "accidents": "minor",
                    "seller_type": "dealer",
                    "inspected": true,
                    "location": "Dubai",
                    "rear_camera": true
                }
            })
        );
    }

    #[test]
    fn an_owners_car_comes_without_the_sites_warranty() {
        let mut owned = corolla();
        owned["assortmentCategory"] = json!("PRIVATE_SELLER");

        let page = read(&html(&owned), "car", datetime!(2026-12-26 10:00 UTC)).unwrap().unwrap();

        let record = serde_json::from_str::<Value>(page.record()).unwrap();
        assert_eq!(record.get("cars24Warranty"), None);
    }

    #[test]
    fn a_booked_car_is_gone() {
        let mut booked = corolla();
        booked["booked"] = json!(true);

        let page = read(&html(&booked), "car", datetime!(2026-12-26 10:00 UTC)).unwrap();

        assert_eq!(page, None);
    }
}
