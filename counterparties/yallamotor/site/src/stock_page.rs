use scraper::Selector;
use serde::Deserialize;
use serde_json::Value;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use web::Mismatch;
use web::flight::Rows;

const SITE: &str = "https://uae.yallamotor.com";

// a page of the site's stock, and the last page it has
pub struct StockPage {
    ads: Vec<Ad>,
    last_page: u16,
}

impl StockPage {
    pub fn last_page(&self) -> u16 {
        self.last_page
    }

    pub fn into_ads(self) -> Vec<Ad> {
        self.ads
    }
}

pub fn read(html: &str, url: &str) -> Result<StockPage, Mismatch> {
    let rows = Rows::new(html);
    let content = rows
        .resolved()
        .find_map(|value| catalog(&value).cloned())
        .ok_or_else(|| Mismatch::new(url, "the page's list of cars"))?;
    let catalog: Catalog = serde_json::from_value(content)
        .map_err(|error| Mismatch::new(url, format!("the page's list of cars: {error}")))?;

    let ads = catalog
        .cars
        .iter()
        .map(|card| card.ad(url))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect();

    Ok(StockPage {
        ads,
        last_page: catalog.total_pages,
    })
}

pub fn selector(css: &str, url: &str) -> Result<Selector, Mismatch> {
    Selector::parse(css).map_err(|error| Mismatch::new(url, format!("{css}: {error}")))
}

// "CVT" is an automatic gearbox, named by how it changes gear
pub fn gearbox(told: &str) -> Option<Transmission> {
    match told.to_lowercase().as_str() {
        "automatic" | "cvt" => Some(Transmission::Automatic),
        "manual" => Some(Transmission::Manual),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    cars: Vec<Card>,
    total_pages: u16,
}

// a card as the page's own data has it
#[derive(Deserialize)]
struct Card {
    ad_id: u64,
    price: Option<i64>,
    #[serde(default)]
    price_hidden: bool,
    year: u16,
    km_driven: u32,
    make_name: String,
    model_name: String,
    transmission_type: Option<String>,
    body_style: Option<String>,
    city: Option<String>,
    complete_url: String,
}

impl Card {
    // none for a car whose price the site keeps to itself
    fn ad(&self, url: &str) -> Result<Option<Ad>, Mismatch> {
        if self.price_hidden || self.price.is_none_or(|price| price <= 0) {
            return Ok(None);
        }

        let unread = |what: String| Mismatch::new(url, format!("car {}: {what}", self.ad_id));
        let price = self.price.unwrap_or_default();

        let make =
            MakeSlug::from_name(&self.make_name).map_err(|error| unread(error.to_string()))?;
        let model =
            ModelSlug::from_name(&self.model_name).map_err(|error| unread(error.to_string()))?;
        let transmission = self.transmission_type.as_deref().and_then(gearbox);
        let body = self.body_style.as_deref().and_then(|body| BodySlug::from_name(body).ok());
        let city = self.city.as_deref().and_then(|city| CitySlug::from_name(city).ok());
        let address = if self.complete_url.starts_with("http") {
            self.complete_url.clone()
        } else {
            format!("{SITE}{}", self.complete_url)
        };

        Ok(Some(Ad::new(
            ListingId::new(&self.ad_id.to_string()),
            &address,
            city,
            Car::new(make, model, Year::new(self.year), transmission, body),
            Kilometres::new(self.km_driven),
            Aed::new(price),
        )))
    }
}

// the cars sit inside a React element the page streams, not in a row of their own
fn catalog(value: &Value) -> Option<&Value> {
    match value {
        Value::Object(map) => {
            let is_catalog =
                map.get("cars").is_some_and(Value::is_array) && map.contains_key("totalPages");

            if is_catalog {
                return Some(value);
            }

            map.values().find_map(catalog)
        }
        Value::Array(items) => items.iter().find_map(catalog),
        Value::Bool(_) | Value::Null | Value::Number(_) | Value::String(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn card(id: u64, price: i64, hidden: bool) -> Value {
        json!({
            "id": id + 999,
            "ad_id": id,
            "price": price,
            "price_hidden": hidden,
            "year": 2020,
            "km_driven": 60000,
            "make_name": "toyota",
            "model_name": "land-cruiser",
            "transmission_type": "CVT",
            "body_style": "SUV / Crossover",
            "city": "Ras Al Khaimah",
            "complete_url": format!("/used-cars/toyota/land-cruiser/2020/used-toyota-land-cruiser-2020-ras-al-khaimah-{id}")
        })
    }

    #[test]
    fn a_page_gives_the_cars_sold_in_the_uae_at_a_price_and_the_last_page() {
        let in_stock = card(1000, 50000, false);
        let hidden = card(2000, 50000, true);
        let free = card(3000, 0, false);
        let catalog = json!({
            "cars": [in_stock, hidden, free],
            "totalPages": 1531
        });
        let stream = format!("3:{catalog}\n");
        let pushed = serde_json::to_string(&stream).unwrap();
        let html = format!("<script>self.__next_f.push([1,{pushed}])</script>");

        let page = read(&html, "https://uae.yallamotor.com/used-cars").unwrap();

        let land_cruiser = Car::new(
            MakeSlug::new("toyota").unwrap(),
            ModelSlug::new("land-cruiser").unwrap(),
            Year::new(2020),
            Some(Transmission::Automatic),
            Some(BodySlug::new("suv-crossover").unwrap()),
        );
        assert_eq!(page.last_page(), 1531);
        assert_eq!(
            page.into_ads(),
            [Ad::new(
                ListingId::new("1000"),
                "https://uae.yallamotor.com/used-cars/toyota/land-cruiser/2020/used-toyota-land-cruiser-2020-ras-al-khaimah-1000",
                Some(CitySlug::new("ras-al-khaimah").unwrap()),
                land_cruiser,
                Kilometres::new(60000),
                Aed::new(50000),
            )]
        );
    }
}
