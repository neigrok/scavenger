use std::fmt;

use crate::buying::value::{Number, Value, Variable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Test {
    AtLeast(Number),
    AtMost(Number),
    OneOf(Vec<Value>),
    NoneOf(Vec<Value>),
}

// one thing asked of a variable: "km at most 100000", "kind one of Mazda 3, Mazda CX-30"
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    variable: Variable,
    test: Test,
}

impl Condition {
    pub fn new(variable: Variable, test: Test) -> Self {
        Self { variable, test }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn test(&self) -> &Test {
        &self.test
    }

    // whether it asks for something, and doesn't only rule something out: an ad needn't deny what it isn't
    pub fn is_asked_for(&self) -> bool {
        match self.test {
            Test::AtLeast(_) | Test::AtMost(_) | Test::OneOf(_) => true,
            Test::NoneOf(_) => false,
        }
    }

    // none when the value is of another sort than the test, which says nothing either way
    pub fn holds(&self, value: &Value) -> Option<bool> {
        match (&self.test, value) {
            (Test::AtLeast(least), Value::Number(number)) => Some(number >= least),
            (Test::AtMost(most), Value::Number(number)) => Some(number <= most),
            (Test::AtLeast(_) | Test::AtMost(_), Value::Text(_) | Value::Flag(_)) => None,
            (Test::OneOf(values), value) => Some(values.iter().any(|one| one.is_same(value))),
            (Test::NoneOf(values), value) => Some(!values.iter().any(|one| one.is_same(value))),
        }
    }
}

impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let listed =
            |values: &[Value]| values.iter().map(Value::to_string).collect::<Vec<_>>().join(", ");

        match &self.test {
            Test::AtLeast(least) => write!(f, "{} at least {least}", self.variable),
            Test::AtMost(most) => write!(f, "{} at most {most}", self.variable),
            Test::OneOf(values) => match values.as_slice() {
                [only] => write!(f, "{} is {only}", self.variable),
                several => write!(f, "{} one of {}", self.variable, listed(several)),
            },
            Test::NoneOf(values) => write!(f, "{} not {}", self.variable, listed(values)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_condition_holds_fails_or_cannot_be_told_from_a_value_of_another_sort() {
        let km = Condition::new(Variable::new("km"), Test::AtMost(Number::new(100_000.0)));
        let make = Condition::new(
            Variable::new("make"),
            Test::NoneOf(vec![Value::text("Big make"), Value::text("Small make")]),
        );

        let told = [
            km.holds(&Value::number(90_000.0)),
            km.holds(&Value::number(100_001.0)),
            km.holds(&Value::text("low")),
            make.holds(&Value::text("big-make")),
            make.holds(&Value::text("Other make")),
        ];

        assert_eq!(
            told,
            [Some(true), Some(false), None, Some(false), Some(true)]
        );
        assert_eq!(
            [km.to_string(), make.to_string()],
            ["km at most 100000", "make not Big make, Small make"]
        );
    }
}
