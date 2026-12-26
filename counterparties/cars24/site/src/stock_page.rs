use serde::Deserialize;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use web::Mismatch;
use web::flight::Rows;

// a page of the site's stock: its cards, from the data the page streams. A page past the last has none
pub fn read(html: &str, url: &str) -> Result<Vec<Ad>, Mismatch> {
    Rows::new(html)
        .objects(&["appointmentId", "listingPriceV2"])
        .into_iter()
        .map(|card| {
            let card: Card = serde_json::from_value(card)
                .map_err(|error| Mismatch::new(url, format!("a car's card: {error}")))?;

            card.ad(url)
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Card {
    appointment_id: String,
    cdp_base_url: String,
    cdp_relative_url: String,
    make: String,
    model: String,
    year: u16,
    odometer: Amount<u32>,
    #[serde(rename = "listingPriceV2")]
    price: Amount<i64>,
    listing_image: Option<ListingImage>,
    location: Option<Location>,
}

#[derive(Deserialize)]
struct Amount<T> {
    value: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListingImage {
    alt_text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    hub_name: Option<String>,
}

impl Card {
    fn ad(&self, url: &str) -> Result<Ad, Mismatch> {
        let unnamed = |error: &dyn std::fmt::Display| {
            Mismatch::new(url, format!("car {}: {error}", self.appointment_id))
        };

        let make = MakeSlug::from_name(&self.make).map_err(|error| unnamed(&error))?;
        let model = ModelSlug::from_name(&self.model).map_err(|error| unnamed(&error))?;

        // a card tells the body and the gearbox only as its photo's caption, "2026 - MG 5 - SEDAN - Petrol - Automatic",
        // which ends at the fuel where the gearbox isn't known
        let caption = self.listing_image.as_ref().and_then(|image| image.alt_text.as_deref());
        let told = caption.unwrap_or_default().rsplit(" - ").collect::<Vec<_>>();
        let (body, transmission) = match told.as_slice() {
            [last, _fuel, body, _name, _year, ..] => (Some(*body), gearbox(last)),
            [_fuel, body, _name, _year] => (Some(*body), None),
            _ => (None, None),
        };
        let body = body.and_then(|body| BodySlug::from_name(body).ok());

        let city = self
            .location
            .as_ref()
            .and_then(|location| location.hub_name.as_deref())
            .and_then(|city| CitySlug::from_name(city).ok());

        Ok(Ad::new(
            ListingId::new(&self.appointment_id),
            &format!("{}{}", self.cdp_base_url, self.cdp_relative_url),
            city,
            Car::new(make, model, Year::new(self.year), transmission, body),
            Kilometres::new(self.odometer.value),
            Aed::new(self.price.value),
        ))
    }
}

pub fn gearbox(told: &str) -> Option<Transmission> {
    match told.to_lowercase().as_str() {
        "automatic" => Some(Transmission::Automatic),
        "manual" => Some(Transmission::Manual),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_card_is_read_through_what_it_refers_to() {
        let price = json!({ "value": 50000, "display": "50,000" });
        let card = json!({
            "appointmentId": "1000",
            "cdpBaseUrl": "https://www.cars24.ae/",
            "cdpRelativeUrl": "buy-used-land-rover-range-rover-2020-cars-abu-dhabi-1000/",
            "make": "LAND ROVER",
            "model": "RANGE ROVER",
            "year": 2020,
            "odometer": { "value": 80000 },
            "listingPriceV2": "$a1",
            "location": { "hubName": "Abu Dhabi" },
            "listingImage": { "altText": "2020 - LAND ROVER RANGE ROVER - SUV - Petrol - Automatic" }
        });
        let stream = format!("a1:{price}\n7f:{card}\n");
        let html = format!(
            "<html><script>self.__next_f.push({})</script></html>",
            json!([1, stream])
        );

        let ads = read(&html, "https://www.cars24.ae/buy-used-cars-uae/?page=1").unwrap();

        let car = Car::new(
            MakeSlug::new("land-rover").unwrap(),
            ModelSlug::new("range-rover").unwrap(),
            Year::new(2020),
            Some(Transmission::Automatic),
            Some(BodySlug::new("suv").unwrap()),
        );
        assert_eq!(
            ads,
            [Ad::new(
                ListingId::new("1000"),
                "https://www.cars24.ae/buy-used-land-rover-range-rover-2020-cars-abu-dhabi-1000/",
                Some(CitySlug::new("abu-dhabi").unwrap()),
                car,
                Kilometres::new(80000),
                Aed::new(50000),
            )]
        );
    }

    #[test]
    fn a_caption_without_its_gearbox_still_tells_the_body() {
        let card = json!({
            "appointmentId": "2000",
            "cdpBaseUrl": "https://www.cars24.ae/",
            "cdpRelativeUrl": "2000/",
            "make": "AUDI",
            "model": "A7",
            "year": 2013,
            "odometer": { "value": 90000 },
            "listingPriceV2": { "value": 40000 },
            "listingImage": { "altText": "2013 - AUDI A7 - SEDAN - Petrol" }
        });
        let html = format!(
            "<script>self.__next_f.push({})</script>",
            json!([1, format!("7f:{card}\n")])
        );

        let ads = read(&html, "page 1").unwrap();

        assert_eq!(ads[0].body(), Some(&BodySlug::new("sedan").unwrap()));
        assert_eq!(ads[0].transmission(), None);
    }

    #[test]
    fn a_page_past_the_last_has_no_cars() {
        assert_eq!(read("<html></html>", "page 99").unwrap(), []);
    }
}
