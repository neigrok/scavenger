use carswitch_domain::delivery::AdPage;
use order_content::offer::{OfferPrice, OfferSheet};
use serde_json::Value;
use time::OffsetDateTime;

// an ad's page as an offer in typed values (docs/offers.md), read from CarSwitch's own record of it: a key the record
// hasn't isn't told
pub fn offer_sheet(page: &AdPage, now: OffsetDateTime) -> OfferSheet {
    let ad = page.ad();
    let record = serde_json::from_str::<Value>(page.record()).unwrap_or_default();
    let car = &record["car"];
    let details = &record["details"];

    let titled = |slug: &str| {
        let words = slug.split('-').map(|word| {
            let mut letters = word.chars();
            let first = letters.next().map(|letter| letter.to_uppercase().to_string());

            first.unwrap_or_default() + letters.as_str()
        });

        words.collect::<Vec<_>>().join(" ")
    };
    let kind = format!(
        "{} {}",
        titled(&ad.make().to_string()),
        titled(&ad.model().to_string())
    );

    let age = (now.year() - i32::from(ad.year().value())).max(1);
    let km = f64::from(ad.km().value());

    // CarSwitch inspects the cars it sells for their owners; a dealer's and a self-sold one it only lists
    let (seller_type, is_inspected) = match car["listingType"].as_str() {
        Some("safe_switch") => (Some("owner"), Some(true)),
        Some("self_switch") => (Some("owner"), None),
        Some("dealer") => (Some("dealer"), None),
        Some(_) | None => (None, None),
    };
    let accidents = details["isAccidented"].as_str().map(|told| match told {
        "never" => "none",
        "minor" => "minor",
        _ => "serious",
    });
    let service_history = details["serviceHistory"].as_str().map(|told| match told {
        "no" => "none",
        told => told.trim_start_matches("in_"),
    });
    let condition = details["overallCondition"].as_str();
    let condition = condition.map(|told| told.trim_end_matches("_condition"));
    let posted_on = car["firstPublishedOn"].as_str().and_then(|at| at.get(..10));

    let sheet = OfferSheet::new(Some(OfferPrice::new(
        &ad.price().amount().to_string(),
        "AED",
    )))
    .with_text("kind", Some(&kind))
    .with_text("trim", car["variant"].as_str())
    .with_number("year", Some(f64::from(ad.year().value())))
    .with_number("km", Some(km))
    .with_number("km_a_year", Some((km / f64::from(age)).round()))
    .with_text("specs", car["regionalSpecs"].as_str())
    .with_text("fuel", car["fuelType"].as_str())
    .with_text("body", car["bodyType"].as_str())
    .with_text("transmission", car["transmission"].as_str())
    .with_text("engine_litres", car["engineSize"].as_str())
    .with_text("accidents", accidents)
    .with_text("service_history", service_history)
    .with_text("condition", condition)
    .with_flag("first_owner", details["firstOwner"].as_bool())
    .with_flag("service_contract", details["serviceContract"].as_bool())
    .with_flag("still_financed", details["currentlyFinanced"].as_bool())
    .with_flag(
        "warranty",
        details["warrantyDetail"]["haveWarranty"].as_bool(),
    )
    .with_text("seller_type", seller_type)
    .with_flag("inspected", is_inspected)
    .with_text("location", car["cityName"].as_str())
    .with_text("first_posted_on", posted_on);

    // its form leaves false what nobody filled in, so only what is true is told: `reversingCamera` is reversing_camera
    let features = record["features"].as_object().into_iter().flatten();
    let features = features.filter(|(_, has)| has.as_bool() == Some(true)).map(|(name, _)| {
        name.chars().fold(String::new(), |words, letter| {
            if letter.is_uppercase() {
                words + " " + &letter.to_lowercase().to_string()
            } else {
                words + &letter.to_string()
            }
        })
    });

    features.fold(sheet, |sheet, feature| {
        sheet.with_flag(&feature, Some(true))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use super::*;
    use crate::testing::ad;

    #[test]
    fn a_car_is_told_from_carswitchs_record_of_it() {
        let record = json!({
            "car": {
                "listingType": "safe_switch",
                "variant": "SE",
                "regionalSpecs": "gcc",
                "fuelType": "petrol",
                "engineSize": "2.5",
                "firstPublishedOn": "2026-11-08T13:08:47.000Z"
            },
            "details": {
                "isAccidented": "never",
                "serviceHistory": "in_agency",
                "overallCondition": "good_condition",
                "firstOwner": false,
                "currentlyFinanced": null
            },
            "features": { "reversingCamera": true, "leatherSeats": false }
        });
        let page = AdPage::new(
            ad(1, 55000),
            "https://carswitch.com/1".to_owned(),
            "Toyota Camry 2020".to_owned(),
            "{}".to_owned(),
            record.to_string(),
        );

        let sheet = offer_sheet(&page, datetime!(2026-12-22 10:00 UTC));

        let written = serde_json::from_str::<Value>(&sheet.json()).unwrap();
        let km = page.ad().km().value();
        assert_eq!(
            written,
            json!({
                "price": { "amount": "55000", "currency": "AED" },
                "attributes": {
                    "kind": "Toyota Camry",
                    "trim": "SE",
                    "year": 2020,
                    "km": km,
                    "km_a_year": (f64::from(km) / 6.0).round() as u32,
                    "specs": "gcc",
                    "fuel": "petrol",
                    "engine_litres": "2.5",
                    "accidents": "none",
                    "service_history": "agency",
                    "condition": "good",
                    "first_owner": false,
                    "seller_type": "owner",
                    "inspected": true,
                    "first_posted_on": "2026-11-08",
                    "reversing_camera": true
                }
            })
        );
    }
}
