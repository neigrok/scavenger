use dubizzle_actions::site::Found;
use dubizzle_domain::car::{CarFilters, Figure, Seller};
use dubizzle_domain::listing::{Listing, ListingId, Rates};
use dubizzle_domain::search::{Emirate, Search, Section};
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use web::Mismatch;
use web::client::{Request, Response};

use crate::SITE;
use crate::pages::algolia;
use crate::pages::payload::{
    Asking, City, Localized, Money, Neighborhoods, Places, RentalPeriod, Text, city_line, english,
    json, place_line,
};

pub fn request(search: &Search, page: u32) -> Request {
    let body = json!({
        "query": search.words(),
        "filters": filters(search),
        "page": page.saturating_sub(1),
        "hitsPerPage": 100,
    });

    algolia::request(search.section(), body)
}

// everything a search lists, for a market: as many to a page as the index serves, each with no more than a line needs
pub fn all_listed_request(search: &Search, page: u32) -> Request {
    let body = json!({
        "query": search.words(),
        "filters": filters(search),
        "page": page.saturating_sub(1),
        "hitsPerPage": 250,
        // a word matched with a typo is mostly another thing, as "petrol" for "patrol": it is let in only when nothing
        // matches as typed
        "typoTolerance": "min",
        "attributesToRetrieve": [
            "uuid", "name", "price", "is_price_hidden", "daily_rental_price", "weekly_rental_price",
            "monthly_rental_price", "rental_type", "absolute_url", "location_list", "city", "neighborhoods",
            "created_at", "added", "bedrooms", "bathrooms", "size", "furnished",
            "details.Year", "details.Kilometers", "details.Regional Specs", "details.Condition", "details.Usage",
            "details.Age",
        ],
        "attributesToHighlight": [],
    });

    algolia::request(search.section(), body)
}

fn filters(search: &Search) -> String {
    let section = match search.section() {
        Section::Motors => {
            "category_v2.slug_paths:\"motors\" AND NOT category_v2.slug_paths:\"motors/rental-cars\""
        }
        Section::RentalCars => "category_v2.slug_paths:\"motors/rental-cars\"",
        Section::Classifieds => "category_v2.slug_paths:\"classified\"",
        Section::PropertyForRent => "categories_v2.slug_paths:\"property-for-rent/residential\"",
        Section::PropertyForSale => "categories_v2.slug_paths:\"property-for-sale/residential\"",
    };

    let mut filters = vec![section.to_owned()];

    if let Some(emirate) = search.emirate() {
        let attribute = city_attribute(search.section());
        filters.push(format!("{attribute}:{}", city(emirate)));
    }

    filters.extend(car_filters(search.car()));

    if let Some(max_price) = search.max_price()
        && is_priced_as_sought(search.section())
    {
        filters.push(format!("price<={}", max_price.value()));
    }

    filters.join(" AND ")
}

// by the names Dubizzle's index gives them: it answers a name it doesn't know with no listings rather than an error
fn car_filters(car: &CarFilters) -> Vec<String> {
    let mut filters = Vec::new();

    let years = car.years();
    filters.extend(years.min().map(|year| format!("year>={}", year.value())));
    filters.extend(years.max().map(|year| format!("year<={}", year.value())));

    // a new car lists 0 km, so it is within any most
    let kilometres = car.kilometres();
    filters.extend(kilometres.min().map(|km| format!("kilometers>={}", km.value())));
    filters.extend(kilometres.max().map(|km| format!("kilometers<={}", km.value())));

    let details = [
        ("Body Type", car.bodies().names()),
        ("Regional Specs", car.specs().names()),
        ("Transmission Type", car.transmissions().names()),
        ("Fuel Type", car.fuels().names()),
    ];
    for (detail, names) in details {
        let any_of = names.iter().map(|name| format!("\"details.{detail}.en.value\":\"{name}\""));
        let any_of = any_of.collect::<Vec<_>>();

        if !any_of.is_empty() {
            filters.push(format!("({})", any_of.join(" OR ")));
        }
    }

    let sellers = car.sellers().chosen().iter().map(|seller| match seller {
        Seller::Owner => "seller_type:OW",
        Seller::Dealer => "seller_type:DL OR seller_type:DS",
    });
    let sellers = sellers.collect::<Vec<_>>();
    if !sellers.is_empty() {
        filters.push(format!("({})", sellers.join(" OR ")));
    }

    filters
}

// a rental car's `price` is its rent for a day, and what is sought is a rent for a month
fn is_priced_as_sought(section: Section) -> bool {
    match section {
        Section::RentalCars => false,
        Section::Motors
        | Section::PropertyForRent
        | Section::PropertyForSale
        | Section::Classifieds => true,
    }
}

fn city_attribute(section: Section) -> &'static str {
    match section {
        Section::Motors | Section::RentalCars | Section::Classifieds => "site.id",
        Section::PropertyForRent | Section::PropertyForSale => "city.id",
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

pub fn read(
    section: Section,
    response: &Response,
    url: &str,
    page: u32,
) -> Result<Found, Mismatch> {
    let value = json(response, url)?;

    let results: Results = serde_path_to_error::deserialize(value)
        .map_err(|error| Mismatch::new(url, format!("its page of results, at {error}")))?;

    let sent = results
        .page
        .checked_add(1)
        .ok_or_else(|| Mismatch::new(url, "a page number Dubizzle sent"))?;

    if sent != page {
        return Err(Mismatch::new(
            url,
            format!("page {page} of results, where Dubizzle sent page {sent}"),
        ));
    }

    let listings = results.hits.iter().map(|hit| hit.listing(section)).collect::<Vec<_>>();
    let last = results.pages == 0 || sent >= results.pages;

    Ok(Found::new(listings, last).with_lists(results.hits_in_all))
}

#[derive(Deserialize)]
struct Results {
    #[serde(default)]
    hits: Vec<Hit>,
    #[serde(rename = "nbPages", default)]
    pages: u32,
    #[serde(default)]
    page: u32,
    #[serde(rename = "nbHits", default)]
    hits_in_all: usize,
}

#[derive(Deserialize)]
struct Hit {
    uuid: String,
    name: Text,
    #[serde(flatten)]
    asking: Asking,
    #[serde(default)]
    daily_rental_price: Option<Money>,
    #[serde(default)]
    weekly_rental_price: Option<Money>,
    #[serde(default)]
    monthly_rental_price: Option<Money>,
    #[serde(default)]
    rental_type: Option<Vec<RentalType>>,
    absolute_url: Localized,
    #[serde(default)]
    location_list: Option<Places>,
    #[serde(default)]
    city: Option<City>,
    #[serde(default)]
    neighborhoods: Option<Neighborhoods>,
    #[serde(default)]
    created_at: Option<i64>,
    #[serde(default)]
    added: Option<i64>,
    // a vehicle's or a thing's details, each by its label
    #[serde(default)]
    details: Option<Value>,
    // a home's
    #[serde(default)]
    bedrooms: Option<Value>,
    #[serde(default)]
    bathrooms: Option<Value>,
    #[serde(default)]
    size: Option<Value>,
    #[serde(default)]
    furnished: Option<bool>,
}

#[derive(Deserialize)]
struct RentalType {
    value: RentalPeriod,
}

impl Hit {
    // a rental car's `price` is its rent for a day, shown or not; its section prices it by the month
    fn listing(&self, section: Section) -> Listing {
        let price = match section {
            Section::RentalCars => self.rates().month(),
            Section::Motors
            | Section::PropertyForRent
            | Section::PropertyForSale
            | Section::Classifieds => self.asking.dirhams(),
        };

        let listing = Listing::new(
            ListingId::new(&self.uuid),
            self.name.english(),
            price,
            &at_uae(&self.absolute_url.en),
        );

        let listing = match self.location() {
            Some(location) => listing.with_location(&location),
            None => listing,
        };

        let listing = listing.with_particulars(self.particulars(section));

        match self.posted_at() {
            Some(posted_at) => listing.with_posted_at(posted_at),
            None => listing,
        }
    }

    // what moves a price in its section, as a line of a market shows it: 2019 · 160000 km · GCC Specs
    fn particulars(&self, section: Section) -> Vec<String> {
        let detail = |label: &str| {
            let detail = self.details.as_ref()?.get(label)?.get("en")?.get("value")?;

            english(detail).filter(|value| !value.is_empty())
        };
        let counted = |count: &Option<Value>, one: &str, many: &str| {
            let count = english(count.as_ref()?)?;

            match count.as_str() {
                "1" => Some(format!("1 {one}")),
                _ => Some(format!("{count} {many}")),
            }
        };

        let particulars = match section {
            Section::Motors | Section::RentalCars => vec![
                detail("Year"),
                detail("Kilometers").map(|kilometers| format!("{kilometers} km")),
                detail("Regional Specs"),
            ],
            Section::Classifieds => vec![detail("Condition"), detail("Usage"), detail("Age")],
            Section::PropertyForRent | Section::PropertyForSale => vec![
                match self.bedrooms.as_ref().and_then(english).as_deref() {
                    Some("0") => Some("studio".to_owned()),
                    Some(_) => counted(&self.bedrooms, "bedroom", "bedrooms"),
                    None => None,
                },
                counted(&self.bathrooms, "bathroom", "bathrooms"),
                self.size.as_ref().and_then(english).map(|size| format!("{size} sqft")),
                self.furnished.map(|furnished| match furnished {
                    true => "furnished".to_owned(),
                    false => "unfurnished".to_owned(),
                }),
            ],
        };

        particulars.into_iter().flatten().collect()
    }

    // the rates its seller shows: `rental_type` names them, and the others stay in the hit, hidden
    fn rates(&self) -> Rates {
        let shown = |period: RentalPeriod, rent: &Option<Money>| {
            let named = self.rental_type.iter().flatten().any(|shown| shown.value == period);

            rent.as_ref().filter(|_| named).and_then(Money::dirhams)
        };

        Rates::new(
            shown(RentalPeriod::Daily, &self.daily_rental_price),
            shown(RentalPeriod::Weekly, &self.weekly_rental_price),
            shown(RentalPeriod::Monthly, &self.monthly_rental_price),
        )
    }

    fn posted_at(&self) -> Option<OffsetDateTime> {
        let seconds = self.created_at.or(self.added)?;

        OffsetDateTime::from_unix_timestamp(seconds).ok()
    }

    fn location(&self) -> Option<String> {
        if let Some(listed) = &self.location_list {
            return place_line(&listed.en);
        }

        let city = self.city.as_ref()?;

        Some(city_line(city, self.neighborhoods.as_ref()))
    }
}

fn at_uae(address: &str) -> String {
    match address.split_once("dubizzle.com") {
        Some((_, path)) if path.starts_with('/') => format!("{SITE}{path}"),
        _ => address.to_owned(),
    }
}

#[cfg(test)]
mod tests {

    use dubizzle_domain::car::{Body, Bounds, Choices, Fuel, Specs, Transmission};
    use dubizzle_domain::listing::Aed;
    use serde_json::{Value, json};

    use super::*;

    fn response(body: Value) -> Response {
        Response::new(200, "application/json", body.to_string().into_bytes())
    }

    #[test]
    fn a_searchs_request_states_its_index_words_city_car_price_and_page() {
        let search = Search::new(
            Section::Motors,
            "Toyota",
            Some(Aed::new(40000)),
            Some(Emirate::Dubai),
        )
        .with_car(
            CarFilters::any()
                .with_bodies(Choices::new(&[Body::Sedan, Body::Hatchback]))
                .with_years(Bounds::new(Some(2020), Some(2022)).unwrap())
                .with_kilometres(Bounds::new(None, Some(90000)).unwrap())
                .with_specs(Choices::new(&[Specs::Gcc]))
                .with_transmissions(Choices::new(&[Transmission::Automatic]))
                .with_fuels(Choices::new(&[Fuel::Petrol]))
                .with_sellers(Choices::new(&[Seller::Owner, Seller::Dealer])),
        );

        let request = request(&search, 2);
        let body: Value = serde_json::from_str(request.body().unwrap()).unwrap();

        assert_eq!(
            request.url(),
            "https://WD0PTZ13ZS-dsn.algolia.net/1/indexes/by_added_desc_motors.com/query"
        );
        assert_eq!(
            body,
            json!({
                "query": "toyota",
                "filters": "category_v2.slug_paths:\"motors\" AND NOT category_v2.slug_paths:\"motors/rental-cars\" AND site.id:2 AND year>=2020 AND year<=2022 AND kilometers<=90000 AND (\"details.Body Type.en.value\":\"Sedan\" OR \"details.Body Type.en.value\":\"Hatchback\") AND (\"details.Regional Specs.en.value\":\"GCC Specs\") AND (\"details.Transmission Type.en.value\":\"Automatic Transmission\") AND (\"details.Fuel Type.en.value\":\"Petrol\") AND (seller_type:OW OR seller_type:DL OR seller_type:DS) AND price<=40000",
                "page": 1,
                "hitsPerPage": 100,
            })
        );
    }

    #[test]
    fn a_search_page_lists_its_hits_newest_first_and_names_the_last_page() {
        let state = response(json!({
            "hits": [
                {
                    "uuid": "101",
                    "name": {"en": "Grey corner sofa"},
                    "price": 900,
                    "absolute_url": {"en": "https://dubai.dubizzle.com/classified/furniture/sofa/101"},
                    "location_list": {"en": ["UAE", "Dubai", "Downtown Dubai"]},
                    "created_at": 1797000000
                },
                {
                    "uuid": "99",
                    "name": {"en": "Blue armchair"},
                    "price": 0,
                    "is_price_hidden": true,
                    "absolute_url": {"en": "https://dubai.dubizzle.com/classified/furniture/sofa/99"}
                }
            ],
            "nbPages": 8,
            "page": 7
        }));

        let found = read(Section::Classifieds, &state, "classified", 8).unwrap();
        let listings = found.listings();

        assert!(found.is_last());
        assert_eq!(listings.len(), 2);
        assert_eq!(listings[0].id().as_str(), "101");
        assert_eq!(listings[0].title(), "Grey corner sofa");
        assert_eq!(listings[0].price(), Some(Aed::new(900)));
        assert_eq!(
            listings[0].url(),
            "https://uae.dubizzle.com/classified/furniture/sofa/101"
        );
        assert_eq!(listings[0].location(), Some("Downtown Dubai, Dubai"));
        assert_eq!(listings[1].price(), None);
    }

    #[test]
    fn a_rental_search_looks_only_at_rental_cars_and_prices_each_by_the_month_it_shows() {
        let search = Search::new(
            Section::RentalCars,
            "toyota corolla",
            Some(Aed::new(2500)),
            Some(Emirate::Dubai),
        );
        let page = response(json!({
            "hits": [
                {
                    "uuid": "303",
                    "name": {"en": "Toyota Corolla 2025, weekly or monthly"},
                    "price": 100.0,
                    "daily_rental_price": 100.0,
                    "weekly_rental_price": 700.0,
                    "monthly_rental_price": 2000.0,
                    "rental_type": [{"value": "weekly", "en": "Weekly"}, {"value": "monthly", "en": "Monthly"}],
                    "absolute_url": {"en": "https://dubai.dubizzle.com/motors/rental-cars/toyota/corolla/303"}
                },
                {
                    "uuid": "404",
                    "name": {"en": "Toyota Corolla 2024, by the day"},
                    "price": 100.0,
                    "daily_rental_price": 100.0,
                    "weekly_rental_price": null,
                    "monthly_rental_price": 1800.0,
                    "rental_type": [{"value": "daily", "en": "Daily"}],
                    "absolute_url": {"en": "https://dubai.dubizzle.com/motors/rental-cars/toyota/corolla/404"}
                }
            ],
            "nbPages": 1,
            "page": 0
        }));

        let request = request(&search, 1);
        let body: Value = serde_json::from_str(request.body().unwrap()).unwrap();
        let found = read(Section::RentalCars, &page, "motors", 1).unwrap();

        assert_eq!(
            body,
            json!({
                "query": "toyota corolla",
                "filters": "category_v2.slug_paths:\"motors/rental-cars\" AND site.id:2",
                "page": 0,
                "hitsPerPage": 100,
            })
        );

        let prices: Vec<_> = found.listings().iter().map(Listing::price).collect();
        assert_eq!(prices, [Some(Aed::new(2000)), Some(Aed::new(3000))]);
    }

    #[test]
    fn a_markets_page_is_large_and_reads_what_moves_each_price_in_its_section() {
        let cars = Search::new(Section::Motors, "tesla model 3", None, Some(Emirate::Dubai));
        let car = response(json!({
            "hits": [{
                "uuid": "101",
                "name": {"en": "Tesla Model 3"},
                "price": 21000,
                "absolute_url": {"en": "https://dubai.dubizzle.com/motors/101"},
                "details": {
                    "Year": {"en": {"label": "Year", "value": 2019}},
                    "Kilometers": {"en": {"label": "Kilometers", "value": 160000}},
                    "Regional Specs": {"en": {"label": "Regional Specs", "value": "GCC Specs"}}
                }
            }],
            "nbHits": 412,
            "nbPages": 2,
            "page": 0
        }));
        let home = response(json!({
            "hits": [{
                "uuid": "202",
                "name": {"en": "Studio with a balcony"},
                "price": 65000,
                "absolute_url": {"en": "https://dubai.dubizzle.com/property-for-rent/202"},
                "bedrooms": 0,
                "bathrooms": 1,
                "size": 570,
                "furnished": false
            }],
            "nbHits": 1,
            "nbPages": 1,
            "page": 0
        }));

        let request = all_listed_request(&cars, 1);
        let body: Value = serde_json::from_str(request.body().unwrap()).unwrap();
        let cars_found = read(Section::Motors, &car, "motors", 1).unwrap();
        let homes_found = read(Section::PropertyForRent, &home, "property", 1).unwrap();

        assert_eq!(body["hitsPerPage"], json!(250));
        assert_eq!(body["query"], json!("tesla model 3"));
        assert_eq!((cars_found.lists(), cars_found.is_last()), (412, false));
        assert_eq!(
            cars_found.listings()[0].particulars(),
            ["2019", "160000 km", "GCC Specs"]
        );
        assert_eq!(
            homes_found.listings()[0].particulars(),
            ["studio", "1 bathroom", "570 sqft", "unfurnished"]
        );
    }

    #[test]
    fn a_page_dubizzle_numbers_otherwise_than_asked_is_a_mismatch() {
        let state = response(json!({"hits": [], "nbPages": 8, "page": 2}));

        let read = read(Section::Motors, &state, "motors", 2);

        assert_eq!(
            read,
            Err(Mismatch::new(
                "motors",
                "page 2 of results, where Dubizzle sent page 3"
            ))
        );
    }
}
