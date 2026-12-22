pub mod advise;
pub mod check_finalists;
pub mod checker;
pub mod critic;
pub mod note_kind;
pub mod rank_offers;
pub mod read_criteria;
pub mod read_offer;
pub mod read_offers;
pub mod read_purchase;
pub mod read_variables;
pub mod set_criteria;

use crate::repositories::{CheckRepository, KindRepository, PurchaseRepository};

// what a task that buys is worked with, beside its searches and what they found
#[derive(Clone, Copy)]
pub struct PurchaseTables<'a> {
    pub purchases: &'a dyn PurchaseRepository,
    pub kinds: &'a dyn KindRepository,
    pub checks: &'a dyn CheckRepository,
}

impl<'a> PurchaseTables<'a> {
    pub fn new(
        purchases: &'a dyn PurchaseRepository,
        kinds: &'a dyn KindRepository,
        checks: &'a dyn CheckRepository,
    ) -> Self {
        Self {
            purchases,
            kinds,
            checks,
        }
    }
}
