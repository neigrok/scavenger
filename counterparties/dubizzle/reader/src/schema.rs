use dubizzle_domain::search::{Body, Emirate, Section};
use serde_json::{Value, json};

pub fn answer_schema() -> Value {
    let sections = Section::all().map(Section::slug);
    let bodies = Body::all().map(Body::name);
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
                    "required": ["section", "words", "bodies", "max_price_aed", "emirate"],
                    "properties": {
                        "section": { "type": "string", "enum": sections },
                        "words": { "type": "string" },
                        "bodies": { "type": "array", "items": { "type": "string", "enum": bodies } },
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
