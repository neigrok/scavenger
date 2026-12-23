use std::fmt;

// a figure kept to a thousandth, so that figures compare and order exactly
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Number(i64);

impl Number {
    const PARTS: f64 = 1000.0;

    pub fn new(value: f64) -> Self {
        Self((value * Self::PARTS).round() as i64)
    }

    pub fn value(self) -> f64 {
        self.0 as f64 / Self::PARTS
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.value())
    }
}

// what is measured or said of an offer, by one name wherever it comes from: "km", "seller_type", "curtain_airbags"
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Variable(String);

impl Variable {
    pub const KIND: &str = "kind";
    pub const PRICE: &str = "price";
    pub const FAIR_PRICE: &str = "fair_price";
    pub const BELOW_FAIR: &str = "below_fair_percent";
    pub const LOSS_A_YEAR: &str = "loss_a_year";
    pub const COST_A_YEAR: &str = "cost_a_year";

    // those the shopper works out itself, which nobody may state
    pub const WORKED_OUT: [&str; 4] = [
        Self::FAIR_PRICE,
        Self::BELOW_FAIR,
        Self::LOSS_A_YEAR,
        Self::COST_A_YEAR,
    ];

    pub fn new(name: &str) -> Self {
        let words = name
            .split(|letter: char| !letter.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>();

        Self(words.join("_"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    // as a person reads it: "curtain_airbags" is "curtain airbags"
    pub fn words(&self) -> String {
        self.0.replace('_', " ")
    }

    pub fn is_worked_out(&self) -> bool {
        Self::WORKED_OUT.contains(&self.as_str())
    }
}

impl fmt::Display for Variable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// words copied from what somebody said or wrote
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote(String);

impl Quote {
    pub fn new(words: &str) -> Self {
        Self(words.trim().to_owned())
    }

    // whether the text holds them, however either is spaced and punctuated
    pub fn is_from(&self, text: &str) -> bool {
        let quoted = Variable::new(&self.0);

        !quoted.as_str().is_empty() && Variable::new(text).as_str().contains(quoted.as_str())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Value {
    Number(Number),
    Text(String),
    Flag(bool),
}

impl Value {
    pub fn number(value: f64) -> Self {
        Self::Number(Number::new(value))
    }

    pub fn text(value: &str) -> Self {
        Self::Text(value.trim().to_owned())
    }

    pub fn as_number(&self) -> Option<Number> {
        match self {
            Value::Number(number) => Some(*number),
            Value::Text(_) | Value::Flag(_) => None,
        }
    }

    // whether two values say the same, however each place spells it: "CX-30" is "cx 30"
    pub fn is_same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Text(one), Value::Text(another)) => {
                Variable::new(one) == Variable::new(another)
            }
            (Value::Number(one), Value::Number(another)) => one == another,
            (Value::Flag(one), Value::Flag(another)) => one == another,
            (Value::Number(_) | Value::Text(_) | Value::Flag(_), _) => false,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Number(number) => write!(f, "{number}"),
            Value::Text(text) => write!(f, "{text}"),
            Value::Flag(true) => write!(f, "yes"),
            Value::Flag(false) => write!(f, "no"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_a_text_are_the_same_however_they_are_spelt() {
        let names = ["Curtain Airbags", "curtain_airbags", " curtain-airbags "].map(Variable::new);
        let spelt = Value::text("CX-30").is_same(&Value::text("cx 30"));
        let another = Value::text("CX-30").is_same(&Value::text("CX-5"));

        assert_eq!(names.map(|name| name.to_string()), ["curtain_airbags"; 3]);
        assert_eq!([spelt, another], [true, false]);
    }
}
