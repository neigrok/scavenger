use dubizzle_domain::search::Section;
use serde_json::Value;
use web::client::Request;

use crate::USER_AGENT;

// Dubizzle's own application and search-only key, the ones its pages hand every visitor (README §6)
const APP_ID: &str = "WD0PTZ13ZS";
const API_KEY: &str = "cdd839b4fdac840289e88633779e8634";

// every section's index lists its newest first, by `added`: the search's stop rule counts on it
pub fn request(section: Section, body: Value) -> Request {
    let index = match section {
        Section::Motors | Section::RentalCars => "by_added_desc_motors.com",
        Section::Classifieds => "by_added_desc_classified.com",
        Section::PropertyForRent => "property-for-rent-residential.com",
        Section::PropertyForSale => "property-for-sale-residential.com",
    };
    let url = format!("https://{APP_ID}-dsn.algolia.net/1/indexes/{index}/query");

    Request::post(&url, body.to_string())
        .with_header("x-algolia-application-id", APP_ID)
        .with_header("x-algolia-api-key", API_KEY)
        .with_header("content-type", "application/json")
        .with_header("user-agent", USER_AGENT)
}
