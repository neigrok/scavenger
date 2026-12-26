use order_content::offer::OfferSheet;
use serde_json::Value;
use time::OffsetDateTime;
use used_cars_actions::ad_page;
use used_cars_domain::ad::Ad;

// an ad as an offer in typed values (docs/offers.md), read from CarSwitch's own record of it: a key the record hasn't
// isn't told
pub fn offer_sheet(ad: &Ad, record: &str, now: OffsetDateTime) -> OfferSheet {
    let record = serde_json::from_str::<Value>(record).unwrap_or_default();
    let car = &record["car"];
    let details = &record["details"];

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

    let sheet = ad_page::offer_sheet(ad, now)
        .with_text("trim", car["variant"].as_str())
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
    use used_cars_actions::testing::ad;

    use super::*;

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
        let ad = ad(1, 55000);

        let sheet = offer_sheet(&ad, &record.to_string(), datetime!(2026-12-22 10:00 UTC));

        let written = serde_json::from_str::<Value>(&sheet.json()).unwrap();
        let km = ad.km().value();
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
