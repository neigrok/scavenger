use carswitch_domain::catalogue::Catalogue;
use serde_json::{Value, json};

pub fn answer_schema(catalogue: &Catalogue) -> Value {
    let cities = catalogue.cities().keys().map(|city| city.as_str()).collect::<Vec<_>>();

    let bodies = catalogue.bodies().keys().map(|body| body.as_str()).collect::<Vec<_>>();

    json!({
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
    })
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
