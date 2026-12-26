use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use used_cars_domain::ad::{Ad, Aed, Car, Kilometres, ListingId, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use web::Mismatch;

// "Export Only", and "For export", by a seller whose cars may not be sold in the UAE
const EXPORT_BADGES: [u32; 2] = [2, 11];

const BODY_SPEC: u32 = 81;
const TRANSMISSION_SPEC: u32 = 22;

// a page of the site's stock, and the last page it links to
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
    let page = Html::parse_document(html);
    let card = selector("li[data-item-id]", url)?;
    let link = selector("a[href]", url)?;

    let ads = page
        .select(&card)
        .map(|card| read_card(card, &link, url))
        .filter_map(Result::transpose)
        .collect::<Result<Vec<_>, _>>()?;

    let last_page = page
        .select(&link)
        .filter_map(|link| link.attr("href"))
        .filter_map(|href| href.split_once("?page="))
        .filter_map(|(_, page)| page.parse::<u16>().ok())
        .max()
        .unwrap_or(1);

    Ok(StockPage { ads, last_page })
}

pub fn selector(css: &str, url: &str) -> Result<Selector, Mismatch> {
    Selector::parse(css).map_err(|error| Mismatch::new(url, format!("{css}: {error}")))
}

pub fn gearbox(told: &str) -> Option<Transmission> {
    match told {
        "Automatic" => Some(Transmission::Automatic),
        "Manual" => Some(Transmission::Manual),
        _ => None,
    }
}

// none for a car nobody in the UAE can be told the price of: one sold for export, or priced on request
fn read_card(card: ElementRef, link: &Selector, url: &str) -> Result<Option<Ad>, Mismatch> {
    let id = card.attr("data-item-id").unwrap_or_default();
    let unread = |what: String| Mismatch::new(url, format!("car {id}: {what}"));

    let listing: Listing = serde_json::from_str(card.attr("data-sp-item").unwrap_or_default())
        .map_err(|error| unread(format!("its listing: {error}")))?;
    let preview: Preview = serde_json::from_str(card.attr("data-fpa-preview").unwrap_or_default())
        .map_err(|error| unread(format!("its preview: {error}")))?;

    let is_for_export = preview.badges.iter().any(|badge| EXPORT_BADGES.contains(badge));

    if is_for_export || listing.price == 0 {
        return Ok(None);
    }

    let address = card
        .select(link)
        .filter_map(|link| link.attr("href"))
        .find(|href| href.ends_with(&format!("-{id}.html")))
        .ok_or_else(|| unread("no link to its page".to_owned()))?;

    let make =
        MakeSlug::from_name(&preview.make.name).map_err(|error| unread(error.to_string()))?;
    let model =
        ModelSlug::from_name(&preview.model.name).map_err(|error| unread(error.to_string()))?;
    let city = preview.place.as_ref().and_then(|place| CitySlug::from_name(&place.name).ok());
    let body = preview.spec(BODY_SPEC).and_then(|body| BodySlug::from_name(body).ok());
    let transmission = preview.spec(TRANSMISSION_SPEC).and_then(gearbox);

    Ok(Some(Ad::new(
        ListingId::new(id),
        address,
        city,
        Car::new(make, model, Year::new(listing.year), transmission, body),
        Kilometres::new(listing.km),
        Aed::new(listing.price),
    )))
}

// the card as the site counts it: its price in dirhams, 0 where it is on request
#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "pr")]
    price: i64,
    km: u32,
    #[serde(rename = "y")]
    year: u16,
}

// the card as the site shows it
#[derive(Deserialize)]
struct Preview {
    make: Named,
    model: Named,
    place: Option<Named>,
    specs: Vec<Spec>,
    #[serde(default)]
    badges: Vec<u32>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Spec {
    id: u32,
    value: String,
}

impl Preview {
    fn spec(&self, id: u32) -> Option<&str> {
        self.specs.iter().find(|spec| spec.id == id).map(|spec| spec.value.as_str())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn card(id: u32, price: i64, badges: Value) -> String {
        let listing = json!({ "pr": price, "km": 60000, "y": 2020 });
        let preview = json!({
            "make": { "name": "Toyota" },
            "model": { "name": "Land Cruiser" },
            "place": { "name": "Ras al-Khaimah" },
            "specs": [{ "id": 81, "value": "SUV" }, { "id": 22, "value": "Automatic" }],
            "badges": badges
        });

        format!(
            "<li data-item-id='{id}' data-sp-item='{listing}' data-fpa-preview='{preview}'>\
             <a href='https://www.dubicars.com/2020-toyota-land-cruiser-{id}.html'>Big car</a></li>"
        )
    }

    #[test]
    fn a_page_gives_the_cars_sold_in_the_uae_at_a_price() {
        let local = card(1000, 50000, json!([4]));
        let export_only = card(2000, 50000, json!([4, 2]));
        let on_request = card(3000, 0, json!([4]));
        let html = format!(
            "<ul>{local}{export_only}{on_request}</ul>\
             <a href='https://www.dubicars.com/uae/used?page=2'>2</a>\
             <a href='https://www.dubicars.com/uae/used?page=30'>30</a>"
        );

        let page = read(&html, "https://www.dubicars.com/uae/used").unwrap();

        let land_cruiser = Car::new(
            MakeSlug::new("toyota").unwrap(),
            ModelSlug::new("land-cruiser").unwrap(),
            Year::new(2020),
            Some(Transmission::Automatic),
            Some(BodySlug::new("suv").unwrap()),
        );
        assert_eq!(page.last_page(), 30);
        assert_eq!(
            page.into_ads(),
            [Ad::new(
                ListingId::new("1000"),
                "https://www.dubicars.com/2020-toyota-land-cruiser-1000.html",
                Some(CitySlug::new("ras-al-khaimah").unwrap()),
                land_cruiser,
                Kilometres::new(60000),
                Aed::new(50000),
            )]
        );
    }
}
