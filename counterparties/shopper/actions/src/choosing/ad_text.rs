use std::collections::BTreeMap;

use serde_json::{Deserializer, Value as Json};
use shopper_domain::buying::offer::Offer;
use shopper_domain::buying::value::{Value, Variable};

// an ad's own text as an agent reads it, beside what its offer says in typed values. A shop's record repeats most of
// those and leaves many fields empty, and an agent pays for each letter it reads: only what is new is kept
pub struct AdText {
    lines: Vec<String>,
    ticked: Vec<String>,
    unticked: Vec<String>,
}

impl AdText {
    pub fn new(offer: &Offer, text: &str) -> Self {
        let mut ad = Self {
            lines: Vec::new(),
            ticked: Vec::new(),
            unticked: Vec::new(),
        };
        let mut records = Deserializer::from_str(text).into_iter::<Json>();
        let mut read = 0;

        while let Some(Ok(record @ (Json::Object(_) | Json::Array(_)))) = records.next() {
            read = records.byte_offset();
            ad.add(offer.attributes(), "", &record);
        }

        let words = text[read..].trim();
        if !words.is_empty() {
            ad.lines.push(words.to_owned());
        }

        ad
    }

    pub fn words(&self) -> String {
        let flags = [("yes", &self.ticked), ("no", &self.unticked)];
        let flags = flags.into_iter().filter(|(_, names)| !names.is_empty());
        let flags = flags.map(|(answer, names)| format!("{answer} to: {}", names.join(" ")));

        self.lines.iter().cloned().chain(flags).collect::<Vec<_>>().join("\n")
    }

    fn add(&mut self, said: &BTreeMap<Variable, Value>, name: &str, field: &Json) {
        let words = match field {
            Json::Null => return,
            Json::Object(fields) => {
                for (name, field) in fields.iter().filter(|(name, _)| !name.starts_with('@')) {
                    self.add(said, name, field);
                }
                return;
            }
            Json::Array(items) => {
                for item in items {
                    self.add(said, name, item);
                }
                return;
            }
            Json::Bool(flag) => {
                let names = if *flag {
                    &mut self.ticked
                } else {
                    &mut self.unticked
                };
                if said.get(&Variable::new(name)) != Some(&Value::Flag(*flag)) {
                    names.push(name.to_owned());
                }
                return;
            }
            Json::Number(number) => number.to_string(),
            Json::String(text) => {
                let is_said =
                    |part: &&str| said.get(&Variable::new(part)) == Some(&Value::Flag(true));
                let new = text.split(", ").filter(|part| !is_said(part)).collect::<Vec<_>>();

                new.join(", ").trim().to_owned()
            }
        };

        let is_said = said
            .get(&Variable::new(name))
            .is_some_and(|value| value.is_same(&Value::text(&words)) || value.to_string() == words);
        if words.is_empty() || is_said {
            return;
        }

        let line = format!("{name}: {words}");
        if !self.lines.contains(&line) {
            self.lines.push(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_tells_only_what_its_offer_does_not_say_already() {
        let attributes = [
            ("year", Value::number(2024.0)),
            ("trim", Value::text("XLI")),
            ("bluetooth", Value::Flag(true)),
            ("usb_port_s", Value::Flag(true)),
            ("warranty", Value::Flag(true)),
        ];
        let attributes = attributes.map(|(name, value)| (Variable::new(name), value));
        let offer = Offer::new(None, BTreeMap::from(attributes));
        let text = concat!(
            r#"{"@type":"Car","trim":"xli","description":"One owner, no accidents","photos":[""],"#,
            r#""details":{"Year":"2024","Audio":"Bluetooth, USB Port(s), Radio","Comfort":"Bluetooth"}}"#,
            "\n\n",
            r#"{"noOfKeys":2,"roof":null,"paidWarranty":true,"warranty":false}"#,
        );

        assert_eq!(
            AdText::new(&offer, text).words(),
            "description: One owner, no accidents\nAudio: Radio\nnoOfKeys: 2\nyes to: paidWarranty\nno to: warranty"
        );
    }

    #[test]
    fn a_text_that_is_no_record_is_kept_whole() {
        let words = "2024 Corolla, one owner.\n\n55,000 AED";

        assert_eq!(AdText::new(&Offer::default(), words).words(), words);
    }
}
