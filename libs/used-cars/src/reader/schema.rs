use serde_json::{Value, json};
use used_cars_domain::catalogue::Catalogue;

pub fn answer_schema(catalogue: &Catalogue) -> Value {
    let cities = catalogue.cities().keys().map(|city| city.as_str()).collect::<Vec<_>>();

    let bodies = catalogue.bodies().keys().map(|body| body.as_str()).collect::<Vec<_>>();

    let mut schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["outcome", "alternatives", "caveats"],
        "properties": {
            "outcome": { "type": "string", "enum": ["search", "unservable"] },
            "reason": { "type": ["string", "null"] },
            "alternatives": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["cities", "models", "bodies", "year", "km", "price_aed", "transmission"],
                    "properties": {
                        "cities": { "type": "array", "items": { "type": "string", "enum": cities } },
                        "models": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "required": ["make", "model"],
                                "properties": {
                                    "make": { "type": "string" },
                                    "model": { "type": ["string", "null"] },
                                },
                            },
                        },
                        "bodies": { "type": "array", "items": { "type": "string", "enum": bodies } },
                        "year": bounds_schema("integer"),
                        "km": bounds_schema("integer"),
                        "price_aed": bounds_schema("number"),
                        // an enum takes one type: the API refuses it beside null, so null is its own branch
                        "transmission": {
                            "anyOf": [{ "type": "string", "enum": ["automatic", "manual"] }, { "type": "null" }],
                        },
                    },
                },
            },
            "caveats": { "type": "array", "items": { "type": "string" } },
        },
    });

    // an enum of nothing is no schema, so a market that names no cities isn't asked for them
    if catalogue.cities().is_empty() {
        let alternative = &mut schema["properties"]["alternatives"]["items"];

        if let Some(required) = alternative["required"].as_array_mut() {
            required.retain(|field| field != "cities");
        }

        if let Some(fields) = alternative["properties"].as_object_mut() {
            fields.shift_remove("cities");
        }
    }

    schema
}

fn bounds_schema(kind: &str) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["min", "max"],
        "properties": {
            "min": { "type": [kind, "null"] },
            "max": { "type": [kind, "null"] },
        },
    })
}
