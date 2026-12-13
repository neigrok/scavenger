use serde_json::{Value, json};
use telegram_domain::category::Category;

// the categories as both readers are shown them: the same words, so a post and an order meet on them
pub fn reference() -> String {
    let listed = Category::all()
        .iter()
        .map(|category| format!("- {}: {}", category.slug(), category.description()))
        .collect::<Vec<_>>();

    format!("The categories, by slug:\n{}", listed.join("\n"))
}

pub fn slugs() -> Value {
    json!(Category::all().iter().map(|category| category.slug()).collect::<Vec<_>>())
}

pub fn price_schema() -> Value {
    json!({
        "anyOf": [
            { "type": "null" },
            {
                "type": "object",
                "properties": {
                    "amount": { "type": "integer" },
                    "currency": { "type": "string" },
                },
                "required": ["amount", "currency"],
                "additionalProperties": false,
            },
        ],
    })
}
