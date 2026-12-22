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
