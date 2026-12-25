use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shopper_domain::buying::offer::{Currency, Money, Offer};
use shopper_domain::buying::value::{Number, Value, Variable};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueDocument {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl From<&Value> for ValueDocument {
    fn from(value: &Value) -> Self {
        match value {
            Value::Flag(flag) => Self::Flag(*flag),
            Value::Number(number) => Self::Number(number.value()),
            Value::Text(text) => Self::Text(text.clone()),
        }
    }
}

impl From<ValueDocument> for Value {
    fn from(document: ValueDocument) -> Self {
        match document {
            ValueDocument::Flag(flag) => Value::Flag(flag),
            ValueDocument::Number(number) => Value::number(number),
            ValueDocument::Text(text) => Value::text(&text),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct MoneyDocument {
    amount: f64,
    currency: String,
}

impl From<&Money> for MoneyDocument {
    fn from(money: &Money) -> Self {
        Self {
            amount: money.amount().value(),
            currency: money.currency().as_str().to_owned(),
        }
    }
}

impl From<MoneyDocument> for Money {
    fn from(document: MoneyDocument) -> Self {
        Money::new(
            Number::new(document.amount),
            Currency::new(&document.currency),
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct OfferDocument {
    #[serde(default)]
    price: Option<MoneyDocument>,
    #[serde(default)]
    attributes: BTreeMap<String, ValueDocument>,
}

impl From<&Offer> for OfferDocument {
    fn from(offer: &Offer) -> Self {
        let attributes = offer.attributes().iter();

        Self {
            price: offer.price().map(MoneyDocument::from),
            attributes: attributes
                .map(|(variable, value)| (variable.to_string(), ValueDocument::from(value)))
                .collect(),
        }
    }
}

impl From<OfferDocument> for Offer {
    fn from(document: OfferDocument) -> Self {
        let attributes = document.attributes.into_iter();
        let attributes =
            attributes.map(|(name, value)| (Variable::new(&name), Value::from(value))).collect();

        Offer::new(document.price.map(Money::from), attributes)
    }
}
