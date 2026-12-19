use std::collections::BTreeMap;

use counterparty_domain::report::Proposed;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use youtube_domain::watched::Heard;

// what the model would search YouTube for, beside the thing itself
#[derive(Deserialize)]
pub struct SearchesIn {
    searches: Vec<String>,
}

impl SearchesIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["searches"],
            "properties": {
                "searches": { "type": "array", "items": { "type": "string" } },
            },
        })
    }

    pub fn searches(&self) -> &[String] {
        &self.searches
    }
}

// the model's answers, each in the place its question's number names, so that none can be missed or mistaken for another
#[derive(Deserialize)]
#[serde(transparent)]
pub struct AnsweredIn {
    answers: BTreeMap<usize, AnswerIn>,
}

#[derive(Deserialize)]
struct AnswerIn {
    claims: Vec<HeardIn>,
    in_short: String,
}

#[derive(Deserialize)]
struct HeardIn {
    video: usize,
    at: String,
    says: String,
    who: String,
}

impl AnsweredIn {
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
                        // what a claim stands on comes first: written after it, the open web's addresses were left empty
                        // in half its reports
                        "required": ["video", "at", "says", "who"],
                        "properties": {
                            "video": { "type": "integer" },
                            "at": { "type": "string" },
                            "says": { "type": "string" },
                            "who": { "type": "string" },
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

    pub fn proposed(&self) -> Vec<Proposed<Heard>> {
        let answers = self.answers.iter().map(|(question, answer)| {
            let claims = answer
                .claims
                .iter()
                .map(|claim| Heard::new(claim.video, &claim.at, &claim.says, &claim.who));

            Proposed::new(*question, &answer.in_short, claims.collect())
        });

        answers.collect()
    }
}
