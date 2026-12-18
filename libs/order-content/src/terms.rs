use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

// an order's content as docs/order-content.md has it; written again from here, the same terms are the same text
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TermsIn {
    want: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget: Option<BudgetIn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    constraints: Vec<ConstraintIn>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    extra: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetIn {
    amount: String,
    currency: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintIn {
    key: String,
    op: OpIn,
    value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    hard: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OpIn {
    Eq,
    In,
    Gte,
    Lte,
    Between,
    Contains,
    Near,
}

impl TermsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "description": "What to look for: an order's content, as the reference describes it.",
            "properties": {
                "want": { "type": "string" },
                "category": { "type": "string" },
                "location": { "type": "string" },
                "budget": {
                    "type": "object",
                    "properties": {
                        "amount": { "type": "string" },
                        "currency": { "type": "string" }
                    },
                    "required": ["amount", "currency"],
                    "additionalProperties": false
                },
                "constraints": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "key": { "type": "string" },
                            "op": { "enum": ["eq", "in", "gte", "lte", "between", "contains", "near"] },
                            "value": {},
                            "hard": { "type": "boolean" }
                        },
                        "required": ["key", "op", "value"],
                        "additionalProperties": false
                    }
                },
                "extra": { "type": "object" }
            },
            "required": ["want"],
            "additionalProperties": false
        })
    }

    // the terms as the text an order holds: the same terms are always the same text
    pub fn json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

// a market order's content without its answer (docs/market-orders.md §1): terms with no budget; written again from
// here, the same segment is the same text, so its market is asked for once for whoever names it
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentIn {
    want: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    constraints: Vec<ConstraintIn>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    extra: Map<String, Value>,
}

impl SegmentIn {
    pub fn schema() -> Value {
        let mut schema = TermsIn::schema();
        if let Some(properties) = schema["properties"].as_object_mut() {
            properties.remove("budget");
        }
        schema["description"] = json!(
            "All the things like this one, whose market its price is read against: the kind of thing, where, and \
             what moves its price most, as the model or the years, in the terms' words. Wider than the terms: no \
             budget, no constraint on price, condition or colour, since what is cheap is to be seen beside the rest. \
             The same for the same kind of thing, as a market is read once for all who name it."
        );

        schema
    }

    pub fn want(&self) -> &str {
        &self.want
    }

    // the segment as the text a market order holds, without its answer: the same segment is always the same text
    pub fn json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}
