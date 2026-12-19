use std::collections::BTreeMap;

use counterparty_domain::report::{Claim, Proposed};
use serde::Deserialize;
use serde_json::{Map, Value, json};

// the model's answers, each in the place its question's number names, so that none can be missed or mistaken for another
#[derive(Deserialize)]
#[serde(transparent)]
pub struct Answered {
    answers: BTreeMap<usize, AnswerIn>,
}

#[derive(Deserialize)]
struct AnswerIn {
    claims: Vec<ClaimIn>,
    in_short: String,
}

#[derive(Deserialize)]
struct ClaimIn {
    page: String,
    says: String,
    who: String,
    when: Option<String>,
}

impl Answered {
    pub fn schema(questions: usize) -> Value {
        let numbers = (1..=questions).map(|number| number.to_string()).collect::<Vec<_>>();
        let answer = json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["claims", "in_short"],
            "properties": {
                "claims": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["page", "says", "who", "when"],
                        "properties": {
                            // an address, or the model leaves it empty as often as not
                            "page": { "type": "string", "format": "uri" },
                            "says": { "type": "string" },
                            "who": { "type": "string" },
                            "when": { "type": ["string", "null"] },
                        },
                    },
                },
                "in_short": { "type": "string" },
            },
        });
        let answers = numbers.iter().map(|number| (number.clone(), answer.clone()));

        json!({
            "type": "object",
            "additionalProperties": false,
            "required": numbers,
            "properties": answers.collect::<Map<_, _>>(),
        })
    }

    pub fn proposed(&self) -> Vec<Proposed<Claim>> {
        let answers = self.answers.iter().map(|(question, answer)| {
            let claims = answer.claims.iter().map(|claim| {
                Claim::new(&claim.says, &claim.who, claim.when.as_deref(), &claim.page)
            });

            Proposed::new(*question, &answer.in_short, claims.collect())
        });

        answers.collect()
    }
}
