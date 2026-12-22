use time::OffsetDateTime;

use crate::buying::value::{Value, Variable};
use crate::listing::{FindingPlace, Listing, ListingNumber};
use crate::task::TaskId;

// what an offer's own words say of a variable, and those words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    variable: Variable,
    value: Value,
    says: String,
}

impl Correction {
    pub fn new(variable: Variable, value: Value, says: &str) -> Self {
        Self {
            variable,
            value,
            says: says.trim().to_owned(),
        }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn says(&self) -> &str {
        &self.says
    }
}

// what came of reading an offer whole, against what was believed of it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    corrections: Vec<Correction>,
    doubts: Vec<String>,
}

impl Checked {
    pub fn new(corrections: Vec<Correction>, doubts: Vec<String>) -> Self {
        Self {
            corrections,
            doubts,
        }
    }

    // only what the offer's own words do say, of what may be said of an offer: a quote that isn't there corrects nothing
    pub fn quoting(self, text: &str) -> Self {
        let plain = |text: &str| Variable::new(text);
        let text = plain(text);
        let corrections = self.corrections.into_iter().filter(|correction| {
            let quoted = plain(&correction.says);

            !correction.variable.is_worked_out()
                && !quoted.as_str().is_empty()
                && text.as_str().contains(quoted.as_str())
        });

        Self {
            corrections: corrections.collect(),
            ..self
        }
    }

    pub fn words(&self) -> String {
        let corrections = self.corrections.iter().map(|correction| {
            format!(
                "{} is {}, as it says \"{}\"",
                correction.variable, correction.value, correction.says
            )
        });
        let doubts = self.doubts.iter().map(|doubt| format!("doubt: {doubt}"));
        let came = corrections.chain(doubts).collect::<Vec<_>>();

        match came.as_slice() {
            [] => "as it was believed to be".to_owned(),
            came => came.join("; "),
        }
    }

    pub fn corrections(&self) -> &[Correction] {
        &self.corrections
    }

    pub fn doubts(&self) -> &[String] {
        &self.doubts
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    task: TaskId,
    listing: ListingNumber,
    // the finding that was read
    place: FindingPlace,
    checked: Checked,
    checked_at: OffsetDateTime,
}

impl Check {
    pub fn new(
        task: TaskId,
        listing: ListingNumber,
        place: FindingPlace,
        checked: Checked,
        checked_at: OffsetDateTime,
    ) -> Self {
        Self {
            task,
            listing,
            place,
            checked,
            checked_at,
        }
    }

    // an offer delivered again, at another price or in other words, is to be read again
    pub fn is_of(&self, listing: &Listing) -> bool {
        self.task == listing.task()
            && self.listing == listing.number()
            && self.place == listing.place()
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn place(&self) -> FindingPlace {
        self.place
    }

    pub fn checked(&self) -> &Checked {
        &self.checked
    }

    pub fn checked_at(&self) -> OffsetDateTime {
        self.checked_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_correction_whose_quote_the_ad_does_not_hold_is_dropped() {
        let correction = |variable: &str, says: &str| {
            Correction::new(Variable::new(variable), Value::Flag(true), says)
        };
        let checked = Checked::new(
            vec![
                correction("export_only", "for  EXPORT only"),
                correction("repainted", "the bonnet was repainted"),
                correction("warranty", ""),
                correction("fair_price", "for export only"),
            ],
            vec!["It is priced low".to_owned()],
        );

        let quoted = checked.quoting("Big car, for export only.\nCall John Doe");

        let variables = quoted.corrections().iter().map(Correction::variable).collect::<Vec<_>>();
        assert_eq!(variables, [&Variable::new("export_only")]);
        assert_eq!(quoted.doubts(), ["It is priced low"]);
    }
}
