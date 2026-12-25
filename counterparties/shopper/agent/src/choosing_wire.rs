use serde::Deserialize;
use serde_json::{Value as Json, json};
use shopper_domain::listing::ListingNumber;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryOffersIn {
    query: String,
}

impl QueryOffersIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "One SELECT, or WITH and a SELECT, over the table offers." }
            },
            "required": ["query"],
            "additionalProperties": false
        })
    }

    pub fn query(&self) -> &str {
        &self.query
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadAdsIn {
    numbers: Vec<u32>,
}

impl ReadAdsIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "numbers": { "type": "array", "items": { "type": "integer" }, "description": "The offers' numbers, six at most." }
            },
            "required": ["numbers"],
            "additionalProperties": false
        })
    }

    pub fn numbers(&self) -> Vec<ListingNumber> {
        self.numbers.iter().copied().map(ListingNumber::new).collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickIn {
    words: String,
    offers: Vec<u32>,
    wakes_on: String,
}

impl PickIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "words": { "type": "string", "description": "Your advice, in their language: each offer by its #number, with its price, why it is worth their money, what stands against it and what to ask its seller, then what you couldn't find out. The chat agent tells them from this alone, so leave nothing out that they should know." },
                "offers": { "type": "array", "items": { "type": "integer" }, "description": "The numbers of the offers you advise, the best first. Empty when none is worth their money." },
                "wakes_on": { "type": "string", "description": "A query of offers that selects the number of each offer worth waking you for, should they ask to watch: one that could beat what you advise now, by what decided it and at a better price. What it finds already is taken as known." }
            },
            "required": ["words", "offers", "wakes_on"],
            "additionalProperties": false
        })
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn wakes_on(&self) -> &str {
        &self.wakes_on
    }

    pub fn offers(&self) -> Vec<ListingNumber> {
        self.offers.iter().copied().map(ListingNumber::new).collect()
    }
}
