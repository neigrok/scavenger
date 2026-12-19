use std::collections::BTreeMap;

use counterparty_domain::report::Proposed;
use reddit_domain::read::Quoted;
use serde::Deserialize;
use serde_json::{Map, Value, json};

// what the model would search Reddit for, beside the thing itself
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
    claims: Vec<QuotedIn>,
    in_short: String,
}

#[derive(Deserialize)]
struct QuotedIn {
    thread: usize,
    message: usize,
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
                        "required": ["thread", "message", "says", "who"],
                        "properties": {
                            "thread": { "type": "integer" },
                            "message": { "type": "integer" },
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

    pub fn proposed(&self) -> Vec<Proposed<Quoted>> {
        let answers = self.answers.iter().map(|(question, answer)| {
            let claims = answer
                .claims
                .iter()
                .map(|claim| Quoted::new(claim.thread, claim.message, &claim.says, &claim.who));

            Proposed::new(*question, &answer.in_short, claims.collect())
        });

        answers.collect()
    }
}
