use dubizzle_domain::listing::ListingPage;
use dubizzle_domain::search::Section;
use order_content::offer::{OfferPrice, OfferSheet};
use time::OffsetDateTime;

// what Dubizzle's page lists under each of these is a list of what the thing has
const FEATURES: [&str; 5] = [
    "Driver Assistance & Safety",
    "Infotainment & Connectivity",
    "Comfort & Convenience",
    "Exterior",
    "Amenities",
];

// a listing's page as an offer in typed values (docs/offers.md): the names owners know, then all else the page lists
pub fn offer_sheet(section: Section, page: &ListingPage, now: OffsetDateTime) -> OfferSheet {
    let listing = page.listing();
    let said = |name: &str| page.details().get(name).map(String::as_str);
    let figure = |name: &str| said(name)?.replace(',', "").parse::<f64>().ok();

    let price = listing.price();
    let price = price.map(|price| OfferPrice::new(&price.value().to_string(), "AED"));

    // "Toyota Yaris SE" of the trim "SE" is a Toyota Yaris
    let trim = said("Trim");
    let kind = said("Make Model Trim")
        .map(|named| trim.and_then(|trim| named.strip_suffix(trim)).unwrap_or(named));

    let year = figure("Year");
    let km = figure("Kilometers");
    let km_a_year = year.zip(km).map(|(year, km)| {
        let age = (f64::from(now.year()) - year).max(1.0);

        (km / age).round()
    });

    let seller_type = said("Seller type").map(|seller| match seller {
        "Owner" => "owner",
        _ => "dealer",
    });
    let specs = said("Regional Specs").map(|specs| specs.trim_end_matches(" Specs").to_lowercase());
    let fuel = said("Fuel Type").map(str::to_lowercase);
    let body = said("Body Type").map(str::to_lowercase);
    let transmission = said("Transmission Type")
        .map(|transmission| transmission.trim_end_matches(" Transmission").to_lowercase());
    let is_export_only = said("Target Market").map(|market| market == "Export Only");
    let posted_on = listing.posted_at().map(|posted_at| posted_at.date().to_string());
    let first_posted_on = listing.first_posted_on().map(|date| date.to_string());

    let sheet = OfferSheet::new(price)
        .with_text("kind", kind)
        .with_text("trim", trim)
        .with_number("year", year)
        .with_number("km", km)
        .with_number("km_a_year", km_a_year)
        .with_text("specs", specs.as_deref())
        .with_text("fuel", fuel.as_deref())
        .with_text("body", body.as_deref())
        .with_text("transmission", transmission.as_deref())
        .with_flag("export_only", is_export_only)
        .with_text("seller_type", seller_type)
        .with_text("seller", page.seller())
        .with_text("location", listing.location())
        .with_text("posted_on", posted_on.as_deref())
        .with_text("first_posted_on", first_posted_on.as_deref())
        .with_text("rent_period", section.rent_period());

    let sheet = FEATURES
        .into_iter()
        .filter_map(said)
        .fold(sheet, |sheet, features| sheet.with_features(features));

    let told = [
        "Make Model Trim",
        "Kilometers",
        "Seller type",
        "Regional Specs",
        "Fuel Type",
        "Body Type",
        "Transmission Type",
        "Target Market",
    ];
    let left = page
        .details()
        .iter()
        .filter(|(name, _)| !told.contains(&name.as_str()) && !FEATURES.contains(&name.as_str()));

    sheet.with_details(&left.map(|(name, value)| (name.clone(), value.clone())).collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use dubizzle_domain::listing::{Aed, Listing, ListingId};
    use serde_json::{Value, json};
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_car_is_told_by_the_names_owners_know_and_by_what_its_page_lists() {
        let details = [
            ("Make Model Trim", "Toyota Yaris SE"),
            ("Trim", "SE"),
            ("Year", "2022"),
            ("Kilometers", "80000"),
            ("Regional Specs", "GCC Specs"),
            ("Fuel Type", "Petrol"),
            ("Seller type", "Dealership/Certified Pre-Owned"),
            ("Target Market", "UAE (can be exported)"),
            ("Transmission Type", "Automatic Transmission"),
            (
                "Driver Assistance & Safety",
                "Front Airbags, Curtain Airbags",
            ),
            ("Warranty", "Yes"),
            ("Horsepower", "Unknown"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
        let listing = Listing::new(
            ListingId::new("101"),
            "TOYOTA YARIS 2022",
            Some(Aed::new(40000)),
            "https://uae.dubizzle.com/motors/used-cars/toyota/yaris/2026/11/18/yaris---101/",
        )
        .with_location("Al Quoz, Dubai")
        .with_posted_at(datetime!(2026-12-20 10:00 UTC));
        let page = ListingPage::new(listing, "", BTreeMap::from(details), Vec::new())
            .with_seller(Some("Big Cars"));

        let sheet = offer_sheet(Section::Motors, &page, datetime!(2026-12-22 10:00 UTC));

        let written = serde_json::from_str::<Value>(&sheet.json()).unwrap();
        assert_eq!(
            written,
            json!({
                "price": { "amount": "40000", "currency": "AED" },
                "attributes": {
                    "kind": "Toyota Yaris",
                    "trim": "SE",
                    "year": 2022,
                    "km": 80000,
                    "km_a_year": 20000,
                    "specs": "gcc",
                    "fuel": "petrol",
                    "transmission": "automatic",
                    "export_only": false,
                    "seller_type": "dealer",
                    "seller": "Big Cars",
                    "location": "Al Quoz, Dubai",
                    "posted_on": "2026-12-20",
                    "first_posted_on": "2026-11-18",
                    "front_airbags": true,
                    "curtain_airbags": true,
                    "warranty": true
                }
            })
        );
    }
}
