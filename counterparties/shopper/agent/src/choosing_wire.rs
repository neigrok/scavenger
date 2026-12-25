use serde::Deserialize;
use serde_json::{Value as Json, json};
use shopper_domain::buying::value::Number;
use shopper_domain::choosing::pick::{Picked, Role};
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
    offers: Vec<PickedIn>,
    wakes_on: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickedIn {
    number: u32,
    told_as: RoleIn,
    name: String,
    usual_price: Option<f64>,
    cost_a_year: Option<f64>,
    speaks_for: Vec<String>,
    speaks_against: Vec<String>,
    to_ask: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoleIn {
    Take,
    Nearest,
    Next,
    AskFirst,
}

impl From<RoleIn> for Role {
    fn from(role: RoleIn) -> Self {
        match role {
            RoleIn::Take => Role::Take,
            RoleIn::Nearest => Role::Nearest,
            RoleIn::Next => Role::Next,
            RoleIn::AskFirst => Role::AskFirst,
        }
    }
}

impl PickIn {
    pub fn schema() -> Json {
        let line = |description: &str| json!({ "type": "array", "items": { "type": "string" }, "description": description });

        json!({
            "type": "object",
            "properties": {
                "words": { "type": "string", "description": "The decision and what it rests on, in their language, three sentences at most: what to take and why it and not the next, or why nothing yet and what would change that." },
                "offers": {
                    "type": "array",
                    "description": "The one to buy, and at most one beside it; up to three beside it when they asked for more to choose from. Empty when nothing comes near.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "number": { "type": "integer", "description": "The offer's number." },
                            "told_as": { "type": "string", "enum": Role::all().map(Role::name), "description": "take: buy this one. nearest: the best there is, when none is good enough. Beside it, ask_first: it would be the better buy if its seller answers to_ask well; next: what to take if those before it are gone." },
                            "name": { "type": "string", "description": "What it is, in two to five words, as they would tell it apart: no price, no place." },
                            "usual_price": { "type": "number", "description": "What others of its kind, age and use ask, in the ad's currency, when you worked it out." },
                            "cost_a_year": { "type": "number", "description": "What a year with it costs them, with what it loses in price, in the ad's currency, when you worked it out." },
                            "speaks_for": line("Why it is the one, for them: up to four lines, a reason each, the weightiest first, none past 120 characters. Its price is shown beside them."),
                            "speaks_against": line("What they give up with it, a line each, four at most."),
                            "to_ask": line("What to ask its seller or see for themselves before paying, a line each, four at most, what decides it first. All that is open or in doubt belongs here.")
                        },
                        "required": ["number", "told_as", "name", "speaks_for", "speaks_against", "to_ask"],
                        "additionalProperties": false
                    }
                },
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

    pub fn offers(&self) -> Vec<Picked> {
        let offers = self.offers.iter().map(|offer| {
            let listing = ListingNumber::new(offer.number);

            Picked::new(listing, offer.told_as.into(), &offer.name)
                .estimated_at(
                    offer.usual_price.map(Number::new),
                    offer.cost_a_year.map(Number::new),
                )
                .argued(
                    offer.speaks_for.clone(),
                    offer.speaks_against.clone(),
                    offer.to_ask.clone(),
                )
        });

        offers.collect()
    }
}
