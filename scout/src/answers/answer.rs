use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::home::Home;

// what a command says, in words and as JSON. Only the body may be long: what stands around it, such as how fresh it is
// and which cursor confirms it, is always printed
pub struct Answer {
    name: String,
    opening: Vec<String>,
    body: Vec<String>,
    closing: Vec<String>,
    facts: Map<String, Value>,
    // the field of the facts that says what the body does
    long_field: &'static str,
}

impl Answer {
    // more than this isn't printed but kept in a file, and its beginning printed
    const MOST_LETTERS: usize = 6000;
    const EXCERPT_LETTERS: usize = 1500;

    pub fn new(name: &str, long_field: &'static str) -> Self {
        Self {
            name: name.to_owned(),
            opening: Vec::new(),
            body: Vec::new(),
            closing: Vec::new(),
            facts: Map::new(),
            long_field,
        }
    }

    pub fn with_opening(self, opening: Vec<String>) -> Self {
        Self { opening, ..self }
    }

    pub fn with_body(self, body: Vec<String>) -> Self {
        Self { body, ..self }
    }

    pub fn with_closing(self, closing: Vec<String>) -> Self {
        Self { closing, ..self }
    }

    pub fn with_fact(mut self, name: &str, value: Value) -> Self {
        self.facts.insert(name.to_owned(), value);

        self
    }

    pub fn text(&self, home: &Home) -> Result<String, Error> {
        let whole = [
            self.opening.as_slice(),
            self.body.as_slice(),
            self.closing.as_slice(),
        ]
        .concat()
        .join("\n");
        let length = self.body.iter().map(|line| line.chars().count() + 1).sum::<usize>();
        if length <= Self::MOST_LETTERS {
            return Ok(whole);
        }

        let path = home.write_result(&format!("{}.txt", self.name), &whole)?;
        let mut left = Self::EXCERPT_LETTERS;
        let mut excerpt = Vec::new();
        for line in &self.body {
            let letters = line.chars().count();
            if letters > left {
                break;
            }
            left -= letters;
            excerpt.push(line.clone());
        }

        let cut = format!(
            "… {} of {} lines are above. ALL OF THEM ARE IN {}",
            excerpt.len(),
            self.body.len(),
            path.display()
        );

        Ok([
            self.opening.clone(),
            excerpt,
            vec![cut],
            self.closing.clone(),
        ]
        .concat()
        .join("\n"))
    }

    pub fn json(&self, home: &Home) -> Result<String, Error> {
        let whole = Value::Object(self.facts.clone()).to_string();
        if whole.chars().count() <= Self::MOST_LETTERS {
            return Ok(whole);
        }

        let path = home.write_result(&format!("{}.json", self.name), &whole)?;
        let mut facts = self.facts.clone();
        facts.insert(self.long_field.to_owned(), Value::Null);
        facts.insert(
            "too_long_to_print".to_owned(),
            json!({ "field": self.long_field, "whole_answer_in": path }),
        );

        Ok(Value::Object(facts).to_string())
    }
}
