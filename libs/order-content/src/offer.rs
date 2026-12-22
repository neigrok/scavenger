use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Number, json};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct OfferPrice {
    amount: String,
    currency: String,
}

impl OfferPrice {
    pub fn new(amount: &str, currency: &str) -> Self {
        Self {
            amount: amount.to_owned(),
            currency: currency.to_owned(),
        }
    }

    pub fn amount(&self) -> &str {
        &self.amount
    }

    pub fn currency(&self) -> &str {
        &self.currency
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum OfferValue {
    Flag(bool),
    Number(Number),
    Text(String),
}

// a thing on offer in typed values, as docs/offers.md has it: the file of a finding whose role is `offer`
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct OfferSheet {
    #[serde(default)]
    price: Option<OfferPrice>,
    #[serde(default)]
    attributes: BTreeMap<String, OfferValue>,
}

impl OfferSheet {
    pub const ROLE: &str = "offer";
    pub const FILE: &str = "offer.json";

    // a text that runs on is a description, which the finding's other files hold
    const LONGEST_TEXT: usize = 120;
    // what pages write where they have nothing to say
    const SAYS_NOTHING: [&str; 6] = ["", "-", "n/a", "other", "unknown", "does not apply"];

    pub fn new(price: Option<OfferPrice>) -> Self {
        Self {
            price,
            attributes: BTreeMap::new(),
        }
    }

    pub fn with_text(self, name: &str, text: Option<&str>) -> Self {
        let text = text.map(str::trim).filter(|text| {
            text.chars().count() <= Self::LONGEST_TEXT
                && !Self::SAYS_NOTHING.contains(&text.to_lowercase().as_str())
        });

        self.with(name, text.map(|text| OfferValue::Text(text.to_owned())))
    }

    pub fn with_number(self, name: &str, number: Option<f64>) -> Self {
        let number = number.and_then(|number| {
            let whole = number as i64;

            if whole as f64 == number {
                Some(Number::from(whole))
            } else {
                Number::from_f64(number)
            }
        });

        self.with(name, number.map(OfferValue::Number))
    }

    pub fn with_flag(self, name: &str, flag: Option<bool>) -> Self {
        self.with(name, flag.map(OfferValue::Flag))
    }

    // each thing a page lists that it has, separated by commas
    pub fn with_features(self, features: &str) -> Self {
        features
            .split(',')
            .filter(|feature| !feature.trim().is_empty())
            .fold(self, |sheet, feature| sheet.with_flag(feature, Some(true)))
    }

    // what a page lists by name, each value as the sort it is: "Yes" a flag, "1,452" a number, and "27 Inches" a number
    // too, whose name says of what: "Screen Size" is screen_size_inches
    pub fn with_details(self, details: &BTreeMap<String, String>) -> Self {
        details.iter().fold(self, |sheet, (name, text)| {
            let text = text.trim();

            if text.eq_ignore_ascii_case("yes") || text.eq_ignore_ascii_case("no") {
                return sheet.with_flag(name, Some(text.eq_ignore_ascii_case("yes")));
            }

            let (figure, unit) = text.split_once(' ').unwrap_or((text, ""));
            let is_unit = unit.chars().all(char::is_alphabetic) && unit.len() <= 12;
            match figure.replace(',', "").parse::<f64>() {
                Ok(number) if is_unit => {
                    let name = Self::name(name);
                    let stem = unit.to_lowercase().chars().take(4).collect::<String>();
                    let name = if name.contains(&stem) {
                        name
                    } else {
                        format!("{name} {unit}")
                    };

                    sheet.with_number(&name, Some(number))
                }
                Ok(_) | Err(_) => sheet.with_text(name, Some(text)),
            }
        })
    }

    // how buyers rate it, as a shop writes it: "4.4 out of 5, 1,452 ratings"
    pub fn with_rating(self, written: Option<&str>) -> Self {
        let Some((stars, ratings)) = written.and_then(|written| written.split_once(" out of 5"))
        else {
            return self;
        };
        let ratings = ratings.chars().filter(char::is_ascii_digit).collect::<String>();

        self.with_number("rating", stars.trim().parse().ok())
            .with_number("ratings", ratings.parse().ok())
    }

    // what is said first stands: a counterparty names what it knows, then adds all else its page lists
    fn with(self, name: &str, value: Option<OfferValue>) -> Self {
        let mut attributes = self.attributes;
        let name = Self::name(name);

        if let Some(value) = value
            && !name.is_empty()
        {
            attributes.entry(name).or_insert(value);
        }

        Self { attributes, ..self }
    }

    // "Child Seat Anchors (ISOFIX)" is child_seat_anchors_isofix
    fn name(text: &str) -> String {
        text.split(|letter: char| !letter.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join("_")
    }

    pub fn price(&self) -> Option<&OfferPrice> {
        self.price.as_ref()
    }

    pub fn attributes(&self) -> &BTreeMap<String, OfferValue> {
        &self.attributes
    }

    pub fn json(&self) -> String {
        json!({ "price": self.price, "attributes": self.attributes }).to_string()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn a_page_s_details_are_told_as_the_sorts_they_are_and_what_is_said_first_stands() {
        let details = [
            ("Brand", "Big brand"),
            ("Screen Size", "27 Inches"),
            ("Doors", "4 door"),
            ("Stock", "1,452"),
            ("Washable", "Yes"),
            ("Resolution", "4K UHD 2160p"),
            ("Horsepower", "Unknown"),
            ("Colour", "Told by the page"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));

        let sheet = OfferSheet::new(Some(OfferPrice::new("149.95", "AED")))
            .with_text("colour", Some("White"))
            .with_text("seller", None)
            .with_rating(Some("4.4 out of 5, 1,452 ratings"))
            .with_features("Curtain Airbags, Child Seat Anchors (ISOFIX), ")
            .with_details(&BTreeMap::from(details));

        let written = serde_json::from_str::<Value>(&sheet.json()).unwrap();
        assert_eq!(
            written,
            json!({
                "price": { "amount": "149.95", "currency": "AED" },
                "attributes": {
                    "brand": "Big brand",
                    "child_seat_anchors_isofix": true,
                    "colour": "White",
                    "curtain_airbags": true,
                    "doors": 4,
                    "rating": 4.4,
                    "ratings": 1452,
                    "resolution": "4K UHD 2160p",
                    "screen_size_inches": 27,
                    "stock": 1452,
                    "washable": true
                }
            })
        );
        assert_eq!(
            serde_json::from_str::<OfferSheet>(&sheet.json()).unwrap(),
            sheet
        );
    }
}
