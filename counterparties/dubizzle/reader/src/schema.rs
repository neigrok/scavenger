use dubizzle_domain::car::{Body, Choice, Fuel, Seller, Specs, Transmission};
use dubizzle_domain::search::{Emirate, Section};
use serde_json::{Value, json};

pub fn answer_schema() -> Value {
    let sections = Section::all().map(Section::slug);
    let bodies = Body::all().iter().map(|body| body.name()).collect::<Vec<_>>();
    let specs = Specs::all().iter().map(|specs| specs.name()).collect::<Vec<_>>();
    let transmissions = Transmission::all().iter().map(|gear| gear.name()).collect::<Vec<_>>();
    let fuels = Fuel::all().iter().map(|fuel| fuel.name()).collect::<Vec<_>>();
    let sellers = Seller::all().iter().map(|seller| seller.name()).collect::<Vec<_>>();
    let emirates = Emirate::all().iter().map(|emirate| emirate.slug()).collect::<Vec<_>>();

    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["outcome", "reason", "searches", "caveats"],
        "properties": {
            "outcome": { "type": "string", "enum": ["search", "unservable"] },
            "reason": { "type": ["string", "null"] },
            "searches": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "section", "words", "bodies", "year_min", "year_max", "km_min", "km_max", "specs",
                        "transmissions", "fuels", "sellers", "max_price_aed", "emirate",
                    ],
                    "properties": {
                        "section": { "type": "string", "enum": sections },
                        "words": { "type": "string" },
                        "bodies": { "type": "array", "items": { "type": "string", "enum": bodies } },
                        "year_min": { "type": ["integer", "null"] },
                        "year_max": { "type": ["integer", "null"] },
                        "km_min": { "type": ["integer", "null"] },
                        "km_max": { "type": ["integer", "null"] },
                        "specs": { "type": "array", "items": { "type": "string", "enum": specs } },
                        "transmissions": { "type": "array", "items": { "type": "string", "enum": transmissions } },
                        "fuels": { "type": "array", "items": { "type": "string", "enum": fuels } },
                        "sellers": { "type": "array", "items": { "type": "string", "enum": sellers } },
                        "max_price_aed": { "type": ["integer", "null"] },
                        // an enum takes one type: the API refuses it beside null, so null is its own branch
                        "emirate": { "anyOf": [{ "type": "string", "enum": emirates }, { "type": "null" }] },
                    },
                },
            },
            "caveats": { "type": "array", "items": { "type": "string" } },
        },
    })
}
