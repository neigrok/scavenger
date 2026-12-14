use std::collections::BTreeMap;

use dubizzle_domain::listing::{Listing, ListingId, ListingPage};
use dubizzle_domain::search::Section;
use scraper::Html;
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use web::Mismatch;
use web::client::{Request, Response};

use crate::pages::algolia;
use crate::pages::payload::{
    Asking, City, Localized, Neighborhoods, Text, city_line, english, json,
};
use crate::{SITE, USER_AGENT};

// a car's or a classified's page is Dubizzle's listing API; a property's is its own hit in Algolia
pub fn request(section: Section, listing: &Listing) -> Request {
    let uuid = listing.id().as_str();

    let path = match section {
        Section::Motors => "motors",
        Section::Classifieds => "classified",
        Section::PropertyForRent | Section::PropertyForSale => {
            return algolia::request(
                section,
                json!({
                    "query": "",
                    "filters": format!("uuid:\"{uuid}\""),
                    "hitsPerPage": 1,
                }),
            );
        }
    };

    Request::get(&format!("{SITE}/{path}/svc/buyer/api/v2/listings/{uuid}/"))
        .with_header("accept", "application/json")
        .with_header("user-agent", USER_AGENT)
}

// the page read from what `asked` answered; it keeps the address the listing was found at, as that is the
// page a seeker opens
pub fn read(
    section: Section,
    listing: &Listing,
    response: &Response,
    asked: &str,
) -> Result<Option<ListingPage>, Mismatch> {
    let value = json(response, asked)?;

    match section {
        Section::Motors | Section::Classifieds => {
            let detail: Detail = serde_json::from_value(value["listing"].clone())
                .map_err(|error| Mismatch::new(asked, format!("the listing's page: {error}")))?;

            Ok(Some(detail.page(listing.url())))
        }
        Section::PropertyForRent | Section::PropertyForSale => {
            let results: Results = serde_json::from_value(value)
                .map_err(|error| Mismatch::new(asked, format!("the listing's page: {error}")))?;

            let Some(hit) = results.hits.into_iter().next() else {
                return Ok(None);
            };

            Ok(Some(hit.page(listing.url())))
        }
    }
}

#[derive(Deserialize)]
struct Results {
    #[serde(default)]
    hits: Vec<PropertyHit>,
}

// a classified's or a car's page, as Dubizzle's listing API serves it
#[derive(Deserialize)]
struct Detail {
    uuid: String,
    name: Text,
    #[serde(flatten)]
    asking: Asking,
    #[serde(default)]
    location: Option<Place>,
    #[serde(default)]
    posted_timestamp: Option<i64>,
    #[serde(default)]
    description: Option<Text>,
    #[serde(default)]
    details: Option<BTreeMap<String, Vec<Entry>>>,
    #[serde(default)]
    photos: Vec<PhotoLink>,
}

impl Detail {
    fn page(&self, url: &str) -> ListingPage {
        let listing = Listing::new(
            ListingId::new(&self.uuid),
            self.name.english(),
            self.asking.dirhams(),
            url,
        );

        let listing = match &self.location {
            Some(place) => listing.with_location(place.name.english().trim_end_matches(", UAE")),
            None => listing,
        };

        let listing = match self.posted_timestamp.and_then(epoch) {
            Some(posted_at) => listing.with_posted_at(posted_at),
            None => listing,
        };

        let description =
            self.description.as_ref().map(Text::english).map(plain).unwrap_or_default();
        let details = self.details.as_ref().map(flatten).unwrap_or_default();

        ListingPage::new(listing, &description, details, photo_urls(&self.photos))
    }
}

// a property, as Algolia's date-ordered index serves it
#[derive(Deserialize)]
struct PropertyHit {
    uuid: String,
    name: Text,
    #[serde(flatten)]
    asking: Asking,
    #[serde(default)]
    description: Option<Text>,
    #[serde(default)]
    photos: Vec<PhotoLink>,
    #[serde(default)]
    city: Option<City>,
    #[serde(default)]
    neighborhoods: Option<Neighborhoods>,
    #[serde(default)]
    added: Option<i64>,
    #[serde(default)]
    property_info: Vec<Info>,
    #[serde(default)]
    amenities_v2: Vec<Amenity>,
    #[serde(default)]
    bedrooms: Option<Value>,
    #[serde(default)]
    bathrooms: Option<Value>,
    #[serde(default)]
    size: Option<Value>,
    #[serde(default)]
    plot_area: Option<Value>,
    #[serde(default)]
    payment_frequency: Option<Localized>,
}

impl PropertyHit {
    fn page(&self, url: &str) -> ListingPage {
        let listing = Listing::new(
            ListingId::new(&self.uuid),
            self.name.english(),
            self.asking.dirhams(),
            url,
        );

        let listing = match &self.city {
            Some(city) => listing.with_location(&city_line(city, self.neighborhoods.as_ref())),
            None => listing,
        };

        let listing = match self.added.and_then(epoch) {
            Some(posted_at) => listing.with_posted_at(posted_at),
            None => listing,
        };

        let description =
            self.description.as_ref().map(Text::english).map(plain).unwrap_or_default();

        ListingPage::new(
            listing,
            &description,
            self.details(),
            photo_urls(&self.photos),
        )
    }

    fn details(&self) -> BTreeMap<String, String> {
        let mut details = BTreeMap::new();

        for info in &self.property_info {
            if let Some(value) = english(&info.value) {
                details.insert(info.label.en.clone(), value);
            }
        }

        for (label, value) in [
            ("Bedrooms", &self.bedrooms),
            ("Bathrooms", &self.bathrooms),
            ("Size", &self.size),
            ("Plot Area", &self.plot_area),
        ] {
            if let Some(value) = value.as_ref().and_then(english) {
                details.insert(label.to_owned(), value);
            }
        }

        if let Some(payment_frequency) = &self.payment_frequency {
            details.insert("Payment Frequency".to_owned(), payment_frequency.en.clone());
        }

        let amenities = self
            .amenities_v2
            .iter()
            .map(|amenity| amenity.en.as_str())
            .collect::<Vec<_>>()
            .join(", ");

        if !amenities.is_empty() {
            details.insert("Amenities".to_owned(), amenities);
        }

        details
    }
}

#[derive(Deserialize)]
struct Place {
    name: Text,
}

#[derive(Deserialize)]
struct Entry {
    label: String,
    value: String,
}

#[derive(Deserialize)]
struct Info {
    label: Localized,
    value: Value,
}

#[derive(Deserialize)]
struct Amenity {
    en: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PhotoLink {
    Url(String),
    Sized { main: Option<String> },
}

impl PhotoLink {
    fn url(&self) -> Option<&str> {
        match self {
            PhotoLink::Url(url) => Some(url),
            PhotoLink::Sized { main } => main.as_deref(),
        }
    }
}

fn photo_urls(photos: &[PhotoLink]) -> Vec<String> {
    photos.iter().filter_map(PhotoLink::url).map(str::to_owned).collect()
}

fn flatten(groups: &BTreeMap<String, Vec<Entry>>) -> BTreeMap<String, String> {
    let mut details = BTreeMap::new();

    for entries in groups.values() {
        for entry in entries {
            details.insert(entry.label.clone(), entry.value.clone());
        }
    }

    details
}

fn epoch(seconds: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(seconds).ok()
}

fn plain(description: &str) -> String {
    if !description.contains('<') {
        return description.to_owned();
    }

    let spaced = description
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<ul>", "\n")
        .replace("</ul>", "\n")
        .replace("<p>", "\n")
        .replace("</p>", "\n")
        .replace("</li>", "\n")
        .replace("<li>", "- ");

    let page = Html::parse_fragment(&spaced);
    let text = page.root_element().text().collect::<String>();

    text.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use dubizzle_domain::listing::Aed;
    use serde_json::json;

    use super::*;

    fn car() -> Listing {
        Listing::new(
            ListingId::new("101"),
            "Toyota Corolla",
            Some(Aed::new(19500)),
            "https://uae.dubizzle.com/motors/used-cars/toyota/corolla/2026/12/10/x---101/",
        )
    }

    fn flat() -> Listing {
        Listing::new(
            ListingId::new("202"),
            "Furnished studio",
            Some(Aed::new(56000)),
            "https://uae.dubizzle.com/property-for-rent/residential/apartmentflat/2026/12/10/studio---202/",
        )
    }

    fn detail_response(listing: Value) -> Response {
        Response::new(
            200,
            "application/json",
            json!({"listing": listing}).to_string().into_bytes(),
        )
    }

    fn algolia_response(hit: Value) -> Response {
        Response::new(
            200,
            "application/json",
            json!({"hits": [hit]}).to_string().into_bytes(),
        )
    }

    #[test]
    fn a_cars_page_gives_what_its_api_states_at_the_address_it_was_found_at() {
        let response = detail_response(json!({
            "uuid": "101",
            "name": "Toyota Corolla XLI 2012 GCC Specs",
            "price": {"raw": "19500.00", "formatted": "19,500", "currency": "AED"},
            "location": {"name": "Green Community, Dubai, UAE"},
            "posted_timestamp": 1796931785,
            "description": "A reliable sedan.",
            "details": {
                "primary": [{"label": "Trim", "value": "XLI", "slug": "motors_trim"}],
                "secondary": [{"label": "Year", "value": "2012", "slug": "year"}]
            },
            "photos": [
                "https://dbz-images.dubizzle.com/images/1.jpg?impolicy=dpc",
                "https://dbz-images.dubizzle.com/images/2.jpg?impolicy=dpc"
            ]
        }));

        let page = read(Section::Motors, &car(), &response, "listing").unwrap().unwrap();

        assert_eq!(page.listing().title(), "Toyota Corolla XLI 2012 GCC Specs");
        assert_eq!(page.listing().url(), car().url());
        assert_eq!(page.listing().price(), Some(Aed::new(19500)));
        assert_eq!(page.listing().location(), Some("Green Community, Dubai"));
        assert_eq!(page.description(), "A reliable sedan.");
        assert_eq!(
            page.details(),
            &BTreeMap::from([
                ("Trim".to_owned(), "XLI".to_owned()),
                ("Year".to_owned(), "2012".to_owned())
            ])
        );
        assert_eq!(
            page.photos(),
            [
                "https://dbz-images.dubizzle.com/images/1.jpg?impolicy=dpc",
                "https://dbz-images.dubizzle.com/images/2.jpg?impolicy=dpc"
            ]
        );
    }

    #[test]
    fn a_propertys_hit_reads_into_the_same_listing() {
        let response = algolia_response(json!({
            "uuid": "b69d2ada-cfbe-404d-9cf2-bce13f7cb5f5",
            "name": {"en": "Furnished studio", "ar": "استوديو مفروش"},
            "price": 56000,
            "description": {"en": "Furnished<br><strong>Features</strong><ul><li>Pool</li></ul>"},
            "photos": [{"main": "https://dbz-images.dubizzle.com/images/3.jpg?impolicy=dpv"}],
            "city": {"id": 2, "name": {"en": "Dubai"}},
            "neighborhoods": {"name": {"en": ["Jumeirah Village Circle (JVC)"]}},
            "added": 1791194184,
            "property_info": [
                {"label": {"en": "Type"}, "value": {"en": "Apartment"}},
                {"label": {"en": "Purpose"}, "value": {"en": "Rent"}}
            ],
            "amenities_v2": [{"en": "Central A/C & Heating"}, {"en": "Balcony"}],
            "bedrooms": 0,
            "bathrooms": 1,
            "size": 612,
            "plot_area": 0,
            "payment_frequency": {"en": "Yearly"}
        }));

        let page = read(Section::PropertyForRent, &flat(), &response, "property").unwrap().unwrap();

        assert_eq!(page.listing().title(), "Furnished studio");
        assert_eq!(page.listing().url(), flat().url());
        assert_eq!(page.listing().price(), Some(Aed::new(56000)));
        assert_eq!(
            page.listing().location(),
            Some("Jumeirah Village Circle (JVC), Dubai")
        );
        assert_eq!(page.description(), "Furnished\nFeatures\n- Pool");
        assert_eq!(
            page.details().get("Amenities").map(String::as_str),
            Some("Central A/C & Heating, Balcony")
        );
        assert_eq!(
            page.details().get("Bathrooms").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            page.photos(),
            ["https://dbz-images.dubizzle.com/images/3.jpg?impolicy=dpv"]
        );
    }

    #[test]
    fn a_propertys_hit_that_is_no_longer_listed_is_gone() {
        let response = Response::new(
            200,
            "application/json",
            json!({"hits": []}).to_string().into_bytes(),
        );

        let page = read(Section::PropertyForRent, &flat(), &response, "property");

        assert_eq!(page, Ok(None));
    }

    #[test]
    fn a_listings_page_is_asked_of_its_sections_api() {
        let car = request(Section::Motors, &car());
        let flat = request(Section::PropertyForRent, &flat());
        let body: Value = serde_json::from_str(flat.body().unwrap()).unwrap();

        assert_eq!(
            car.url(),
            "https://uae.dubizzle.com/motors/svc/buyer/api/v2/listings/101/"
        );
        assert_eq!(
            flat.url(),
            "https://WD0PTZ13ZS-dsn.algolia.net/1/indexes/property-for-rent-residential.com/query"
        );
        assert_eq!(
            body,
            json!({"query": "", "filters": "uuid:\"202\"", "hitsPerPage": 1})
        );
    }
}
