use async_trait::async_trait;
use shopper_domain::buying::check::Checked;
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::dossier::Dossier;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the offer can't be read whole: {reason}")]
pub struct CheckerError {
    reason: String,
}

impl CheckerError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// an offer to be read whole, beside what is believed of it and what it is judged by
#[derive(Clone, Copy, Debug)]
pub struct Finalist<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub dossier: &'a Dossier,
    pub criteria: &'a Criteria,
}

// reads an offer's own words against what is believed of it, as a buyer who expects a catch. It never says which offer is
// better: it corrects what is known, and the ranking follows
#[async_trait]
pub trait Checker: Send + Sync {
    async fn check(&self, finalist: &Finalist<'_>) -> Result<Checked, CheckerError>;
}
