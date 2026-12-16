use amazon_actions::reader::ReaderError;
use amazon_domain::price::Aed;
use amazon_domain::reading::OrderReading;
use amazon_domain::search::Search;
use serde::Deserialize;
use serde_json::{Value, json};

// the model's answer, as its schema asks for it
#[derive(Deserialize)]
pub struct Answered {
    outcome: Outcome,
    reason: Option<String>,
    searches: Vec<Proposed>,
    caveats: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Search,
    Unservable,
}

#[derive(Deserialize)]
struct Proposed {
    words: String,
    max_price_aed: Option<u64>,
}

impl Answered {
    pub fn schema() -> Value {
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
                        "required": ["words", "max_price_aed"],
                        "properties": {
                            "words": { "type": "string" },
                            "max_price_aed": { "type": ["integer", "null"] },
                        },
                    },
                },
                "caveats": { "type": "array", "items": { "type": "string" } },
            },
        })
    }

    pub fn into_reading(self) -> Result<OrderReading, ReaderError> {
        match (self.outcome, self.reason) {
            (Outcome::Unservable, Some(reason)) if !reason.trim().is_empty() => {
                Ok(OrderReading::Unservable { reason })
            }
            (Outcome::Unservable, _) => Err(ReaderError::Unusable {
                reason: "an unservable reading without a reason".to_owned(),
            }),
            (Outcome::Search, _) => {
                let searches = self
                    .searches
                    .iter()
                    .map(|proposed| {
                        let max_price = proposed.max_price_aed.map(|dirhams| Aed::new(dirhams, 0));

                        Search::new(&proposed.words, max_price)
                    })
                    .collect();

                Ok(OrderReading::Search {
                    searches,
                    caveats: self.caveats,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_reads_as_the_searches_it_proposes() {
        let text = r#"{
            "outcome": "search",
            "reason": null,
            "searches": [
                {"words": "Floor Lamp", "max_price_aed": 200},
                {"words": "table lamp", "max_price_aed": null}
            ],
            "caveats": ["how warm its light is"]
        }"#;

        let reading = serde_json::from_str::<Answered>(text).unwrap().into_reading().unwrap();

        assert_eq!(
            reading,
            OrderReading::Search {
                searches: vec![
                    Search::new("floor lamp", Some(Aed::new(200, 0))),
                    Search::new("table lamp", None),
                ],
                caveats: vec!["how warm its light is".to_owned()],
            }
        );
    }

    #[test]
    fn an_unservable_answer_must_say_why() {
        let text = r#"{"outcome": "unservable", "reason": " ", "searches": [], "caveats": []}"#;

        let error = serde_json::from_str::<Answered>(text).unwrap().into_reading().unwrap_err();

        assert_eq!(
            error,
            ReaderError::Unusable {
                reason: "an unservable reading without a reason".to_owned()
            }
        );
    }
}
