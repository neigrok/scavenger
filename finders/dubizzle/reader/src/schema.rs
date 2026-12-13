use dubizzle_domain::search::{Emirate, Section};
use serde_json::{Value, json};

pub fn answer_schema() -> Value {
    let sections = Section::all().map(Section::slug);
    let emirates = Emirate::all()
        .iter()
        .map(|emirate| Value::from(emirate.slug()))
        .chain([Value::Null])
        .collect::<Vec<_>>();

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
                    "required": ["section", "words", "max_price_aed", "emirate"],
                    "properties": {
                        "section": { "type": "string", "enum": sections },
                        "words": { "type": "string" },
                        "max_price_aed": { "type": ["integer", "null"] },
                        "emirate": { "type": ["string", "null"], "enum": emirates },
                    },
                },
            },
            "caveats": { "type": "array", "items": { "type": "string" } },
        },
    })
}
