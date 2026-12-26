use serde::Deserialize;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, MakeSlug, ModelSlug};
use web::Mismatch;

use crate::car::page_address;

pub const PAGE_SIZE: usize = 50;

// the cars free to buy, `AV`; one that is `CT` is reserved by somebody
pub const URL: &str = "https://www.automall.ae/bff/v2/vehicles\
    ?q=type%3Dauto_used_automobiles%7Cprice%3E0%7Cattributes.auto_sap_vehicle_status.values.EN%3DAV\
    &fields=id%7Cprice\
    %7Cattributes.auto_sap_make.values.EN%20as%20make\
    %7Cattributes.auto_sap_model.values.EN%20as%20model\
    %7Cattributes.auto_sap_model_year.values.EN%20as%20modelYear\
    %7Cattributes.auto_sap_odometer.values.EN%20as%20odometer\
    %7Cattributes.auto_sap_body_type.values.EN%20as%20bodyType\
    %7Cattributes.auto_sap_transmission_type.values.EN%20as%20transmissionType";

pub struct StockPage {
    ads: Vec<Ad>,
    is_last: bool,
}

impl StockPage {
    pub fn is_last(&self) -> bool {
        self.is_last
    }

    pub fn into_ads(self) -> Vec<Ad> {
        self.ads
    }
}

pub fn read(body: &[u8], url: &str) -> Result<StockPage, Mismatch> {
    let rows: Vec<Vehicle> = serde_json::from_slice(body)
        .map_err(|error| Mismatch::new(url, format!("a list of cars: {error}")))?;
    let is_last = rows.len() < PAGE_SIZE;

    let ads = rows
        .iter()
        .filter(|vehicle| !vehicle.is_commercial())
        .map(|vehicle| vehicle.ad(url))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(StockPage { ads, is_last })
}

// what the list and a car's own record both say of it
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vehicle {
    id: String,
    // the record of one car tells it elsewhere
    price: Option<f64>,
    make: String,
    model: String,
    model_year: String,
    odometer: String,
    body_type: Option<String>,
    transmission_type: Option<String>,
    vehicle_usage: Option<String>,
}

impl Vehicle {
    pub fn with_price(self, price: f64) -> Self {
        Self {
            price: Some(price),
            ..self
        }
    }

    // a van is sold only to who holds a trade licence
    pub fn is_commercial(&self) -> bool {
        self.vehicle_usage.as_deref() == Some("LV")
    }

    pub fn ad(&self, url: &str) -> Result<Ad, Mismatch> {
        let unread = |what: String| Mismatch::new(url, format!("car {}: {what}", self.id));

        let make = MakeSlug::from_name(&self.make).map_err(|error| unread(error.to_string()))?;
        let model = ModelSlug::from_name(&self.model).map_err(|error| unread(error.to_string()))?;

        let year = self
            .model_year
            .parse::<u16>()
            .map_err(|error| unread(format!("a year of {}: {error}", self.model_year)))?;
        let km = self
            .odometer
            .parse::<u32>()
            .map_err(|error| unread(format!("a mileage of {}: {error}", self.odometer)))?;
        let price = self.price.ok_or_else(|| unread("no price".to_owned()))?;

        let body = self.body_type.as_deref().and_then(|body| BodySlug::from_name(body).ok());
        let listing = ListingId::new(&self.id);
        let address = page_address(&listing);

        Ok(Ad::new(
            listing,
            &address,
            None,
            Car::new(make, model, Year::new(year), self.transmission(), body),
            Kilometres::new(km),
            Aed::new(price.round() as i64),
        ))
    }

    // `AUTOMATIC` and `MANUAL`, or a gearbox by its make-up: `8AT`, `CVT`, `6MT`
    fn transmission(&self) -> Option<Transmission> {
        let told = self.transmission_type.as_deref()?.trim();

        if told.is_empty() {
            return None;
        }

        if told == "MANUAL" || told.ends_with("MT") {
            return Some(Transmission::Manual);
        }

        Some(Transmission::Automatic)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_list_gives_the_cars_anybody_can_buy() {
        let car = json!({
            "id": "CAR1",
            "price": 49999.5,
            "make": "TOYOTA",
            "model": "LAND CRUISER",
            "modelYear": "2020",
            "odometer": "60000",
            "bodyType": "SUV",
            "transmissionType": "8AT",
            "vehicleUsage": "01"
        });
        let mut van = car.clone();
        van["id"] = json!("VAN1");
        van["vehicleUsage"] = json!("LV");

        let page = read(json!([car, van]).to_string().as_bytes(), URL).unwrap();

        let land_cruiser = Car::new(
            MakeSlug::new("toyota").unwrap(),
            ModelSlug::new("land-cruiser").unwrap(),
            Year::new(2020),
            Some(Transmission::Automatic),
            Some(BodySlug::new("suv").unwrap()),
        );
        assert!(page.is_last());
        assert_eq!(
            page.into_ads(),
            [Ad::new(
                ListingId::new("CAR1"),
                "https://www.automall.ae/en/used-cars-shop/details/CAR1",
                None,
                land_cruiser,
                Kilometres::new(60000),
                Aed::new(50000),
            )]
        );
    }
}
