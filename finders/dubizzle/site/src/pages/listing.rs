use std::collections::BTreeMap;

use dubizzle_domain::listing::{Aed, Listing, ListingId, ListingPage};
use scraper::Html;
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;
use web::Mismatch;

use crate::pages::document::{Localized, Money, Text, action, english, is_missing, place_line};
use crate::pages::search::RESULTS;

// a listing's page, or None where Dubizzle shows it's gone: its not-found page, or the search results it sends a
// taken-down listing's address to. A page that reads as neither no longer reads as Dubizzle's
pub fn read(state: &Value, url: &str) -> Result<Option<ListingPage>, Mismatch> {
    if let Some(payload) = action(state, "listings/detailRequest/fulfilled") {
        let detail: Detail = serde_json::from_value(payload["listing"].clone())
            .map_err(|error| Mismatch::new(url, format!("the listing's page: {error}")))?;

        return Ok(Some(detail.page(url)));
    }

    if let Some(payload) = action(state, "listings/detailPropertyRequest/fulfilled") {
        let detail: Property = serde_json::from_value(payload.clone())
            .map_err(|error| Mismatch::new(url, format!("the property's page: {error}")))?;

        return Ok(Some(detail.page(url)));
    }

    if is_missing(state) || action(state, RESULTS).is_some() {
        return Ok(None);
    }

    Err(Mismatch::new(
        url,
        "the listing's page: it carries neither a listing nor a sign that it's gone",
    ))
}

// a classified's or a car's page
#[derive(Deserialize)]
struct Detail {
    uuid: String,
    name: Text,
    #[serde(default)]
    price: Option<Money>,
    #[serde(default)]
    is_price_hidden: bool,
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
            self.price(),
            url,
        );

        // the country goes, as a search's places drop it: everything here is in the UAE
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
        let details = self
            .details
            .as_ref()
            .map(|groups| {
                let mut details = BTreeMap::new();

                for entries in groups.values() {
                    for entry in entries {
                        details.insert(entry.label.clone(), entry.value.clone());
                    }
                }

                details
            })
            .unwrap_or_default();

        ListingPage::new(listing, &description, details, photo_urls(&self.photos))
    }

    fn price(&self) -> Option<Aed> {
        if self.is_price_hidden {
            return None;
        }

        self.price.as_ref().and_then(Money::dirhams)
    }
}

#[derive(Deserialize)]
struct Property {
    uuid: String,
    name: Text,
    #[serde(default)]
    price: Option<Money>,
    #[serde(default)]
    is_price_hidden: bool,
    #[serde(default)]
    description: Option<Text>,
    #[serde(default)]
    photos: Vec<PhotoLink>,
    #[serde(default)]
    location_path: Vec<Place>,
    #[serde(default)]
    posted_on: Option<String>,
    #[serde(default)]
    property_info: Vec<Info>,
    #[serde(default)]
    summary: Vec<Info>,
    #[serde(default)]
    amenities: Vec<Amenity>,
}

impl Property {
    fn page(&self, url: &str) -> ListingPage {
        let listing = Listing::new(
            ListingId::new(&self.uuid),
            self.name.english(),
            self.price(),
            url,
        );

        let places = self
            .location_path
            .iter()
            .map(|place| place.name.english().to_owned())
            .collect::<Vec<_>>();

        let listing = match place_line(&places) {
            Some(location) => listing.with_location(&location),
            None => listing,
        };

        let listing = match self.posted_on.as_deref().and_then(seconds).and_then(epoch) {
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

    fn price(&self) -> Option<Aed> {
        if self.is_price_hidden {
            return None;
        }

        self.price.as_ref().and_then(Money::dirhams)
    }

    fn details(&self) -> BTreeMap<String, String> {
        let mut details = BTreeMap::new();

        for info in self.property_info.iter().chain(self.summary.iter()) {
            if let Some(value) = english(&info.value) {
                details.insert(info.label.en.clone(), value);
            }
        }

        let amenities = self
            .amenities
            .iter()
            .map(|amenity| amenity.name.en.as_str())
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
    name: Localized,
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

fn epoch(seconds: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(seconds).ok()
}

fn seconds(posted_on: &str) -> Option<i64> {
    posted_on.parse().ok()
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
    use serde_json::json;

    use super::*;

    #[test]
    fn a_listings_page_gives_what_it_states_and_nothing_else() {
        let state = json!({
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/detailRequest/fulfilled",
                "payload": {"listing": {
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
                }}
            }]}}
        });

        let page = read(
            &state,
            "https://uae.dubizzle.com/motors/used-cars/toyota/corolla/2026/12/10/x/",
        )
        .unwrap()
        .unwrap();

        assert_eq!(page.listing().title(), "Toyota Corolla XLI 2012 GCC Specs");
        assert_eq!(page.listing().price(), Some(Aed::new(19500)));
        assert_eq!(page.listing().location(), Some("Green Community, Dubai"));
        assert_eq!(
            page.listing().posted_at(),
            OffsetDateTime::from_unix_timestamp(1796931785).ok()
        );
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
    fn a_propertys_page_reads_its_own_shape_into_the_same_listing() {
        let state = json!({
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/detailPropertyRequest/fulfilled",
                "payload": {
                    "uuid": "b69d2ada-cfbe-404d-9cf2-bce13f7cb5f5",
                    "name": {"en": "Furnished studio", "ar": "استوديو مفروش"},
                    "price": 56000,
                    "description": {"en": "Furnished<br><strong>Features</strong><ul><li>Pool</li></ul>"},
                    "photos": [{"main": "https://dbz-images.dubizzle.com/images/3.jpg?impolicy=dpv"}],
                    "location_path": [
                        {"name": {"en": "UAE"}},
                        {"name": {"en": "Dubai"}},
                        {"name": {"en": "Jumeirah Village Circle (JVC)"}}
                    ],
                    "posted_on": "1791194184",
                    "property_info": [
                        {"label": {"en": "Type"}, "value": {"en": "Apartment"}},
                        {"label": {"en": "Purpose"}, "value": {"en": "Rent"}}
                    ],
                    "summary": [
                        {"label": {"en": "Bathrooms"}, "value": {"en": 1}}
                    ],
                    "amenities": [
                        {"name": {"en": "Central A/C & Heating"}},
                        {"name": {"en": "Balcony"}}
                    ]
                }
            }]}}
        });

        let page = read(
            &state,
            "https://uae.dubizzle.com/property-for-rent/residential/apartmentflat/2026/10/5/studio/",
        )
        .unwrap()
        .unwrap();

        assert_eq!(page.listing().title(), "Furnished studio");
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
    fn a_listing_dubizzle_took_down_is_gone_whether_it_shows_not_found_or_search_results() {
        let not_found = json!({"page": "/404", "props": {"pageProps": {}}});
        let sent_to_results = json!({
            "page": "/[...slug]",
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/fetchListingDataForQuery/fulfilled",
                "payload": {"hits": [], "pagination": {"page": 0, "totalPages": 1}}
            }]}}
        });

        assert_eq!(
            read(&not_found, "https://uae.dubizzle.com/classified/101/"),
            Ok(None)
        );
        assert_eq!(
            read(&sent_to_results, "https://uae.dubizzle.com/classified/101/"),
            Ok(None)
        );
    }

    #[test]
    fn a_page_that_reads_as_no_listing_and_not_gone_is_a_mismatch() {
        let renamed = json!({
            "page": "/[...slug]",
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/listingDetail/fulfilled",
                "payload": {"uuid": "101"}
            }]}}
        });

        assert_eq!(
            read(&renamed, "https://uae.dubizzle.com/classified/101/"),
            Err(Mismatch::new(
                "https://uae.dubizzle.com/classified/101/",
                "the listing's page: it carries neither a listing nor a sign that it's gone"
            ))
        );
    }
}
