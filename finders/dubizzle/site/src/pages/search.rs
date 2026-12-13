use dubizzle_actions::site::Found;
use dubizzle_domain::listing::{Aed, Listing, ListingId};
use dubizzle_domain::search::{Emirate, Search, Section};
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;
use url::form_urlencoded;
use web::Mismatch;

use crate::SITE;
use crate::pages::document::{Localized, Money, Text, action, place_line};

pub const RESULTS: &str = "listings/fetchListingDataForQuery/fulfilled";

// the words and the emirate, which Dubizzle's server applies; it applies no price cap from an address, so the cap
// is the finder's own
pub fn url(search: &Search, page: u32) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());

    query.append_pair("keywords", search.words());

    if let Some(emirate) = search.emirate() {
        query.append_pair("city", &city(emirate).to_string());
    }

    query.append_pair("sorting", "date_desc");

    if page > 1 {
        query.append_pair("page", &page.to_string());
    }

    format!(
        "{SITE}/{}/search/?{}",
        path(search.section()),
        query.finish()
    )
}

fn path(section: Section) -> &'static str {
    match section {
        Section::Motors => "motors",
        Section::PropertyForRent => "en/property-for-rent/residential",
        Section::PropertyForSale => "en/property-for-sale/residential",
        Section::Classifieds => "classified",
    }
}

fn city(emirate: Emirate) -> u8 {
    match emirate {
        Emirate::Dubai => 2,
        Emirate::AbuDhabi => 3,
        Emirate::RasAlKhaimah => 11,
        Emirate::Sharjah => 12,
        Emirate::Fujairah => 13,
        Emirate::Ajman => 14,
        Emirate::UmmAlQuwain => 15,
    }
}

// a page of results, and whether it's the last; Dubizzle counts its pages from 0, the finder from 1, so a page
// numbered otherwise says the address no longer asks for the page it means
pub fn read(state: &Value, url: &str, page: u32) -> Result<Found, Mismatch> {
    let payload = action(state, RESULTS).ok_or_else(|| Mismatch::new(url, "a page of results"))?;

    let results: Results = serde_json::from_value(payload.clone())
        .map_err(|error| Mismatch::new(url, format!("its page of results: {error}")))?;

    let sent = results.pagination.page + 1;

    if sent != page {
        return Err(Mismatch::new(
            url,
            format!("page {page} of results, where Dubizzle sent page {sent}"),
        ));
    }

    let listings = results.hits.iter().map(Hit::listing).collect::<Vec<_>>();
    let last = results.pagination.total_pages == 0
        || results.pagination.page + 1 >= results.pagination.total_pages;

    Ok(Found::new(listings, last))
}

#[derive(Deserialize)]
struct Results {
    #[serde(default)]
    hits: Vec<Hit>,
    pagination: Pagination,
}

#[derive(Deserialize)]
struct Pagination {
    page: u32,
    #[serde(rename = "totalPages")]
    total_pages: u32,
}

#[derive(Deserialize)]
struct Hit {
    uuid: String,
    name: Text,
    #[serde(default)]
    price: Option<Money>,
    absolute_url: Localized,
    #[serde(default)]
    location_list: Option<Places>,
    #[serde(default)]
    city: Option<City>,
    #[serde(default)]
    neighborhoods: Option<Neighbourhoods>,
    #[serde(default)]
    created_at: Option<i64>,
    #[serde(default)]
    added: Option<i64>,
    #[serde(default)]
    is_price_hidden: bool,
}

impl Hit {
    fn listing(&self) -> Listing {
        let listing = Listing::new(
            ListingId::new(&self.uuid),
            self.name.english(),
            self.price(),
            &at_uae(&self.absolute_url.en),
        );

        let listing = match self.location() {
            Some(location) => listing.with_location(&location),
            None => listing,
        };

        match self.posted_at() {
            Some(posted_at) => listing.with_posted_at(posted_at),
            None => listing,
        }
    }

    fn price(&self) -> Option<Aed> {
        if self.is_price_hidden {
            return None;
        }

        self.price.as_ref().and_then(Money::dirhams)
    }

    fn posted_at(&self) -> Option<OffsetDateTime> {
        let seconds = self.created_at.or(self.added)?;

        OffsetDateTime::from_unix_timestamp(seconds).ok()
    }

    fn location(&self) -> Option<String> {
        if let Some(listed) = &self.location_list {
            return place_line(&listed.en);
        }

        let city = &self.city.as_ref()?.name.en;
        let area = self.neighborhoods.as_ref().and_then(|areas| areas.name.en.first());

        Some(match area {
            Some(area) => format!("{area}, {city}"),
            None => city.clone(),
        })
    }
}

#[derive(Deserialize)]
struct Places {
    #[serde(default)]
    en: Vec<String>,
}

#[derive(Deserialize)]
struct City {
    name: Localized,
}

#[derive(Deserialize)]
struct Neighbourhoods {
    name: Places,
}

fn at_uae(address: &str) -> String {
    match address.split_once("dubizzle.com") {
        Some((_, path)) if path.starts_with('/') => format!("{SITE}{path}"),
        _ => address.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_search_page_lists_its_hits_newest_first_and_names_the_last_page() {
        let state = json!({
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/fetchListingDataForQuery/fulfilled",
                "payload": {
                    "hits": [
                        {
                            "uuid": "101",
                            "name": {"en": "Grey corner sofa"},
                            "price": 900,
                            "absolute_url": {"en": "https://dubai.dubizzle.com/classified/furniture-home-garden/furniture/sofas/2026/12/12/grey-corner-sofa-2-101---101/"},
                            "location_list": {"en": ["UAE", "Dubai", "Downtown Dubai"]},
                            "created_at": 1797000000
                        },
                        {
                            "uuid": "99",
                            "name": {"en": "Blue armchair"},
                            "price": 0,
                            "is_price_hidden": true,
                            "absolute_url": {"en": "https://dubai.dubizzle.com/classified/furniture-home-garden/furniture/sofas/2026/12/10/blue-armchair-2-99---99/"}
                        }
                    ],
                    "pagination": {"page": 7, "totalPages": 8}
                }
            }]}}
        });

        let found = read(&state, "https://uae.dubizzle.com/classified/search/", 8).unwrap();
        let listings = found.listings();

        assert!(found.is_last());
        assert_eq!(listings.len(), 2);
        assert_eq!(listings[0].id().as_str(), "101");
        assert_eq!(listings[0].title(), "Grey corner sofa");
        assert_eq!(listings[0].price(), Some(Aed::new(900)));
        assert_eq!(
            listings[0].url(),
            "https://uae.dubizzle.com/classified/furniture-home-garden/furniture/sofas/2026/12/12/grey-corner-sofa-2-101---101/"
        );
        assert_eq!(listings[0].location(), Some("Downtown Dubai, Dubai"));
        assert_eq!(
            listings[0].posted_at(),
            OffsetDateTime::from_unix_timestamp(1797000000).ok()
        );
        assert_eq!(listings[1].price(), None);
    }

    #[test]
    fn a_page_dubizzle_numbers_otherwise_than_asked_is_a_mismatch() {
        let state = json!({
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/fetchListingDataForQuery/fulfilled",
                "payload": {"hits": [], "pagination": {"page": 2, "totalPages": 8}}
            }]}}
        });

        let read = read(&state, "https://uae.dubizzle.com/motors/search/?page=2", 2);

        assert_eq!(
            read,
            Err(Mismatch::new(
                "https://uae.dubizzle.com/motors/search/?page=2",
                "page 2 of results, where Dubizzle sent page 3"
            ))
        );
    }

    #[test]
    fn a_searchs_address_states_its_section_words_emirate_and_page_but_not_its_price() {
        let search = Search::new(
            Section::Motors,
            "Toyota Corolla",
            Some(Aed::new(40000)),
            Some(Emirate::Dubai),
        );
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);

        assert_eq!(
            url(&search, 2),
            "https://uae.dubizzle.com/motors/search/?keywords=toyota+corolla&city=2&sorting=date_desc&page=2"
        );
        assert_eq!(
            url(&sofas, 1),
            "https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc"
        );
        assert_eq!(
            url(
                &Search::new(Section::PropertyForRent, "studio", None, None),
                1
            ),
            "https://uae.dubizzle.com/en/property-for-rent/residential/search/?keywords=studio&sorting=date_desc"
        );
        assert_eq!(
            url(
                &Search::new(Section::PropertyForSale, "villa", None, None),
                1
            ),
            "https://uae.dubizzle.com/en/property-for-sale/residential/search/?keywords=villa&sorting=date_desc"
        );
    }
}
