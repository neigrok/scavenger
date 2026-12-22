use std::collections::BTreeMap;
use std::fmt;

use crate::buying::value::{Number, Value, Variable};

// an ISO 4217 code
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Currency(String);

impl Currency {
    pub fn new(code: &str) -> Self {
        Self(code.trim().to_uppercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Money {
    amount: Number,
    currency: Currency,
}

impl Money {
    pub fn new(amount: Number, currency: Currency) -> Self {
        Self { amount, currency }
    }

    pub fn amount(&self) -> Number {
        self.amount
    }

    pub fn currency(&self) -> &Currency {
        &self.currency
    }
}

// 40,000 AED: whole units, in groups of three
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = self.amount.value().round() as i64;
        let digits = whole.unsigned_abs().to_string();
        let sign = if whole < 0 { "-" } else { "" };
        let grouped = digits
            .as_bytes()
            .rchunks(3)
            .rev()
            .map(|group| String::from_utf8_lossy(group).into_owned())
            .collect::<Vec<_>>()
            .join(",");

        write!(f, "{sign}{grouped} {}", self.currency.as_str())
    }
}

// what a counterparty tells of a thing on offer in typed values (docs/offers.md): its price, and all it says of it by
// name. What it doesn't say isn't there
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    price: Option<Money>,
    attributes: BTreeMap<Variable, Value>,
}

impl Offer {
    pub fn new(price: Option<Money>, attributes: BTreeMap<Variable, Value>) -> Self {
        Self { price, attributes }
    }

    pub fn price(&self) -> Option<&Money> {
        self.price.as_ref()
    }

    pub fn attributes(&self) -> &BTreeMap<Variable, Value> {
        &self.attributes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_is_written_in_whole_units_and_groups_of_three() {
        let written = [7.0, 40_000.4, 1_250_000.0, -1_500.0]
            .map(|amount| Money::new(Number::new(amount), Currency::new("aed")).to_string());

        assert_eq!(
            written,
            ["7 AED", "40,000 AED", "1,250,000 AED", "-1,500 AED"]
        );
    }
}
