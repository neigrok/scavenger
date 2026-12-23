use time::OffsetDateTime;

use crate::buying::value::{Quote, Value, Variable};
use crate::listing::ListingNumber;
use crate::task::TaskId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SellerAnswerError {
    #[error("\"{0}\" is worked out from the rest: no seller answers it")]
    WorkedOut(Variable),
    #[error(
        "\"{0}\" is not in what their person told you: copy their own words, or ask them what the seller said"
    )]
    Untold(String),
}

// what an offer's seller answered its person, for one variable, in the words they passed it on in. It holds however often
// the offer is delivered again, until the seller says otherwise
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SellerAnswer {
    task: TaskId,
    listing: ListingNumber,
    variable: Variable,
    value: Value,
    says: Quote,
    told_at: OffsetDateTime,
}

impl SellerAnswer {
    pub fn new(
        task: TaskId,
        listing: ListingNumber,
        variable: Variable,
        value: Value,
        says: &str,
        told_at: OffsetDateTime,
    ) -> Self {
        Self {
            task,
            listing,
            variable,
            value,
            says: Quote::new(says),
            told_at,
        }
    }

    // only what may be said of an offer, and what its person did tell
    pub fn quoted_from(self, told: &str) -> Result<Self, SellerAnswerError> {
        if self.variable.is_worked_out() {
            return Err(SellerAnswerError::WorkedOut(self.variable));
        }
        if !self.says.is_from(told) {
            return Err(SellerAnswerError::Untold(self.says.as_str().to_owned()));
        }

        Ok(self)
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn says(&self) -> &str {
        self.says.as_str()
    }

    pub fn told_at(&self) -> OffsetDateTime {
        self.told_at
    }
}
