pub mod advise;
pub mod check_finalists;
pub mod checker;
pub mod critic;
pub mod note_kind;
pub mod note_seller_answers;
pub mod rank_offers;
pub mod read_criteria;
pub mod read_offer;
pub mod read_offers;
pub mod read_purchase;
pub mod read_variables;
pub mod set_criteria;

use shopper_domain::task::TaskId;

use crate::repositories::{
    CheckRepository, ChoiceRepository, KindRepository, PurchaseRepository, SellerAnswerRepository,
    StoreError,
};
use crate::tasks::task_agent::Buyer;

// what a task that buys is worked with, beside its searches and what they found
#[derive(Clone, Copy)]
pub struct PurchaseTables<'a> {
    pub purchases: &'a dyn PurchaseRepository,
    pub choices: &'a dyn ChoiceRepository,
    pub kinds: &'a dyn KindRepository,
    pub checks: &'a dyn CheckRepository,
    pub seller_answers: &'a dyn SellerAnswerRepository,
}

impl<'a> PurchaseTables<'a> {
    pub fn new(
        purchases: &'a dyn PurchaseRepository,
        choices: &'a dyn ChoiceRepository,
        kinds: &'a dyn KindRepository,
        checks: &'a dyn CheckRepository,
        seller_answers: &'a dyn SellerAnswerRepository,
    ) -> Self {
        Self {
            purchases,
            choices,
            kinds,
            checks,
            seller_answers,
        }
    }

    // who buys for a task; nobody for one that only finds something out
    pub async fn buyer(&self, task: TaskId) -> Result<Option<Buyer>, StoreError> {
        if self.choices.find(task).await?.is_some() {
            return Ok(Some(Buyer::Choosing));
        }
        let purchase = self.purchases.find(task).await?;

        Ok(purchase.map(|_| Buyer::Ranking))
    }
}
