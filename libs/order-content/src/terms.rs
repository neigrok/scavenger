use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

// what a model wrote that no order can hold
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    // a field of a few words that runs on, as a model caught in a loop writes it
    #[error(
        "its `{field}` runs to {length} characters, where the few words it takes are {} at most",
        ContentError::FEW_WORDS
    )]
    Wordy { field: &'static str, length: usize },
    #[error("it can't be written: {0}")]
    Unwritable(#[from] serde_json::Error),
}

impl ContentError {
    // the most characters of the fields that say a thing, a kind or a place in a few words
    const FEW_WORDS: usize = 120;

    fn refuse_wordy(fields: &[(&'static str, Option<&str>)]) -> Result<(), Self> {
        let wordy = fields.iter().find_map(|&(field, value)| {
            let length = value?.chars().count();

            (length > Self::FEW_WORDS).then_some(ContentError::Wordy { field, length })
        });

        match wordy {
            Some(wordy) => Err(wordy),
            None => Ok(()),
        }
    }
}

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
    // the terms as a model writes them, held to the schema whole: each value has its types and no object takes keys of
    // its own, so `extra`, which is anything else, is left to the code that writes an order
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "description": "What to look for: an order's content, as the reference describes it.",
            "properties": {
                "want": {
                    "type": "string",
                    "description": "The thing itself, in a few words, as a seller would list it: \"Toyota Camry\", \
                                    \"Maxi-Cosi Pebble 360\", \"infant car seat\". The place, the money and the rest \
                                    go in fields of their own."
                },
                "category": {
                    "type": "string",
                    "description": "The kind of thing, in a word or two: \"cars\", \"baby car seat\"."
                },
                "location": {
                    "type": "string",
                    "description": "Where, in a word or two: \"Dubai\", \"UAE\"."
                },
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
                    "description": "What else it is or should be, one thing each: the years, the mileage, the size.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "key": {
                                "type": "string",
                                "description": "What it is about, in a word: \"year\", \"km\", \"brand\"."
                            },
                            "op": { "enum": ["eq", "in", "gte", "lte", "between", "contains", "near"] },
                            "value": {
                                "anyOf": [
                                    { "type": "string" },
                                    { "type": "number" },
                                    { "type": "boolean" },
                                    { "type": "array", "items": { "type": "string" } },
                                    { "type": "array", "items": { "type": "number" } }
                                ]
                            },
                            "hard": { "type": "boolean" }
                        },
                        "required": ["key", "op", "value"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["want"],
            "additionalProperties": false
        })
    }

    // the terms as the text an order holds: the same terms are always the same text
    pub fn json(&self) -> Result<String, ContentError> {
        ContentError::refuse_wordy(&[
            ("want", Some(&self.want)),
            ("category", self.category.as_deref()),
            ("location", self.location.as_deref()),
        ])?;

        Ok(serde_json::to_string(self)?)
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
            "All the things like this one, whose market its price is read against: the thing in `want`, the place in \
             `location`, and what moves its price most, as the model or the years, in `constraints`. Wider than the \
             terms: no budget, no constraint on price, condition or colour, since what is cheap is to be seen beside \
             the rest. The same for the same kind of thing, as a market is read once for all who name it."
        );

        schema
    }

    pub fn want(&self) -> &str {
        &self.want
    }

    // the segment as the text a market order holds, without its answer: the same segment is always the same text
    pub fn json(&self) -> Result<String, ContentError> {
        ContentError::refuse_wordy(&[
            ("want", Some(&self.want)),
            ("category", self.category.as_deref()),
            ("location", self.location.as_deref()),
        ])?;

        Ok(serde_json::to_string(self)?)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_terms_and_the_segment_hold_a_model_to_typed_values_and_closed_objects() {
        let mut open = Vec::new();
        let mut schemas = vec![
            ("terms".to_owned(), TermsIn::schema()),
            ("segment".to_owned(), SegmentIn::schema()),
        ];

        while let Some((path, schema)) = schemas.pop() {
            let Value::Object(schema) = schema else {
                continue;
            };
            let is_typed = ["type", "anyOf", "enum"].iter().any(|key| schema.contains_key(*key));
            let is_open_object = schema.get("type") == Some(&Value::from("object"))
                && schema.get("additionalProperties") != Some(&Value::Bool(false));
            if !is_typed || is_open_object {
                open.push(path.clone());
            }

            let properties = schema.get("properties").and_then(Value::as_object);
            for (name, property) in properties.into_iter().flatten() {
                schemas.push((format!("{path}.{name}"), property.clone()));
            }
            let variants = schema.get("anyOf").and_then(Value::as_array);
            for (number, variant) in variants.into_iter().flatten().enumerate() {
                schemas.push((format!("{path}|{number}"), variant.clone()));
            }
            if let Some(items) = schema.get("items") {
                schemas.push((format!("{path}[]"), items.clone()));
            }
        }

        assert_eq!(open, Vec::<String>::new());
    }

    #[test]
    fn a_segment_whose_want_runs_on_in_a_loop_is_no_order() {
        let looped = "Toyota Corolla — end — ".repeat(40);
        let segment = json!({ "want": looped, "location": "UAE" });
        let short = json!({ "want": "Toyota Corolla", "location": "UAE" });

        let looped = serde_json::from_value::<SegmentIn>(segment).unwrap().json();
        let short = serde_json::from_value::<SegmentIn>(short).unwrap().json();

        assert_eq!(
            looped.unwrap_err().to_string(),
            "its `want` runs to 920 characters, where the few words it takes are 120 at most"
        );
        assert_eq!(
            short.unwrap(),
            r#"{"want":"Toyota Corolla","location":"UAE"}"#
        );
    }
}
